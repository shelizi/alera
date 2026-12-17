# Isolated WSLC acceptance for the exact private Cloud/Caddy images.
# Build with wslc build --target private and wslc build -f Dockerfile.private-proxy.
# WSLC has no Compose command or read-only rootfs/security-opt flags: verify
# equivalent loopback networking, UID, mounted secret separation and HTTP
# behavior here; keep smoke.sh for full Linux Compose policy acceptance.
param(
    [Parameter(Mandatory=$true)][string]$CloudImage,
    [Parameter(Mandatory=$true)][string]$ProxyImage,
    [string]$PreviousCloudImage
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'smoke-wslc-relay.ps1')
Add-Type -AssemblyName System.Net.Http
function Wslc-Checked {
    & wslc.exe @args
    if ($LASTEXITCODE -ne 0) { throw 'WSLC fixture command failed' }
}
function Require($condition, [string]$message) {
    if (!$condition) { throw $message }
}
$prefix = 'alera-wslc-qa-' + [Guid]::NewGuid().ToString('N').Substring(0, 12)
$db = "$prefix-db"
$secrets = "$prefix-secrets"
$backups = "$prefix-backups"
$diagnostics = "$prefix-diagnostics"
$dbCreated = $false
$secretsCreated = $false
$backupsCreated = $false
$diagnosticsCreated = $false
$cloud = $null
$proxy = $null
$http = $null
$envArgs = @(
    '--env', 'ALERA_DEPLOYMENT_MODE=private',
    '--env', 'DATABASE_DRIVER=sqlite',
    '--env', 'ALERA_SQLITE_PATH=/var/lib/alera-cloud/private.sqlite',
    '--env', 'ALERA_BIND=127.0.0.1:6769',
    '--env', 'ALERA_PRIVATE_PROXY_SOURCE=local',
    '--env', 'ALERA_PUBLIC_BASE_URL=https://alera-smoke.invalid',
    '--env', 'ALERA_SIGNING_KEY_ID=wslc-smoke-fixture',
    '--env', 'ALERA_SIGNING_SEED_B64URL_FILE=/run/secrets/alera/signing-seed',
    '--env', 'ALERA_GOOGLE_CLIENT_ID=',
    '--env', 'ALERA_GOOGLE_CLIENT_SECRET_FILE=',
    '--env', 'ALERA_GITHUB_CLIENT_ID=',
    '--env', 'ALERA_GITHUB_CLIENT_SECRET_FILE='
)
$envArgs += @(
    '--env', 'ALERA_PRIVATE_DIAGNOSTICS_DIR=/var/lib/alera-diagnostics',
    '--env', 'ALERA_PRIVATE_HISTORY_SAMPLES=4',
    '--env', 'ALERA_SQLITE_BACKUP_DIR=/var/lib/alera-backups'
)
$mounts = @('--volume', "${db}:/var/lib/alera-cloud", '--volume', "${secrets}:/run/secrets/alera:ro",
    '--volume', "${backups}:/var/lib/alera-backups", '--volume', "${diagnostics}:/var/lib/alera-diagnostics")
$identity = @('--user','65532:65532','--cap-drop','ALL','--memory','512m')
function Stop-Fixture {
    if ($script:proxy) {
        Wslc-Checked stop $script:proxy | Out-Null
        Wslc-Checked rm $script:proxy | Out-Null
        $script:proxy = $null
    }
    if ($script:cloud) {
        Wslc-Checked stop $script:cloud | Out-Null
        Wslc-Checked rm $script:cloud | Out-Null
        $script:cloud = $null
    }
}
function Start-Fixture([int]$generation,[string]$image=$CloudImage,[switch]$Restored) {
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $c = "$prefix-cloud-$generation"
    $settings = @($envArgs)
    if($Restored){
        $settings = @($settings | ForEach-Object {
            switch -Exact ($_) {
                'ALERA_SQLITE_PATH=/var/lib/alera-cloud/private.sqlite' { 'ALERA_SQLITE_PATH=/var/lib/alera-cloud/restored.sqlite' }
                'ALERA_PRIVATE_DIAGNOSTICS_DIR=/var/lib/alera-diagnostics' { 'ALERA_PRIVATE_DIAGNOSTICS_DIR=/var/lib/alera-diagnostics/restored' }
                'ALERA_SQLITE_BACKUP_DIR=/var/lib/alera-backups' { 'ALERA_SQLITE_BACKUP_DIR=' }
                default { $_ }
            }
        })
    }
    Wslc-Checked run --detach --name $c --pull never @identity @mounts @settings --publish "127.0.0.1:${port}:8080" $image private serve | Out-Null
    $script:cloud = $c
    $ready = $false
    for($i=0;$i -lt 40;$i++){
        try {
            & wslc.exe exec $c curl -fsS --max-time 3 http://127.0.0.1:6769/health 2>$null | Out-Null
            if($LASTEXITCODE -eq 0){$ready=$true;break}
        } catch {
            # PowerShell 5 can turn native stderr into a terminating error.
            # Preserve the bounded readiness loop and the container log.
        }
        Start-Sleep -Seconds 1
    }
    Require $ready 'Cloud loopback health failed'
    $p = "$prefix-proxy-$generation"
    Wslc-Checked run --detach --name $p --pull never --user 65532:65532 --cap-drop ALL --memory 128m --network "container:$c" --entrypoint caddy $ProxyImage run --config /etc/caddy/Caddyfile --adapter caddyfile | Out-Null
    $script:proxy = $p
    $script:origin = "http://127.0.0.1:$port"
    $ready = $false
    for($i=0;$i -lt 40;$i++){
        try {
            $res = Request GET '/health'
            if($res.status -eq 200){$ready=$true;break}
        } catch {}
        Start-Sleep -Milliseconds 500
    }
    Require $ready 'Caddy loopback health failed'
    Require ((Wslc-Checked exec $c id -u | Out-String).Trim() -eq '65532') 'Cloud must run nonroot'
    Require ((Wslc-Checked exec $p id -u | Out-String).Trim() -eq '65532') 'Proxy must run nonroot'
    Wslc-Checked exec $c test -r /run/secrets/alera/signing-seed
    Wslc-Checked exec $p test ! -e /run/secrets/alera/signing-seed
    Wslc-Checked exec $p test ! -e /var/lib/alera-backups
    Wslc-Checked exec $p test ! -e /var/lib/alera-diagnostics
    foreach($cfg in @('Caddyfile','Caddyfile.https','Caddyfile.forwarded','alera-api.caddy')){
        Require ((Wslc-Checked exec $p stat -c '%a' "/etc/caddy/$cfg" | Out-String).Trim() -eq '444') 'Config file mode mismatch'
        Wslc-Checked exec $p test ! -w "/etc/caddy/$cfg"
    }
}
function Request([string]$method,[string]$path,$value=$null,[string]$token='') {
    $req = [Net.Http.HttpRequestMessage]::new([Net.Http.HttpMethod]::new($method),($script:origin + $path))
    try{
        if($value -ne $null){
            $req.Content = [Net.Http.StringContent]::new((ConvertTo-Json -InputObject $value -Depth 20 -Compress),[Text.Encoding]::UTF8,'application/json')
        }
        if($token){$req.Headers.Authorization = [Net.Http.Headers.AuthenticationHeaderValue]::new('Bearer',$token)}
        $res = $http.SendAsync($req).GetAwaiter().GetResult()
        try{
            return @{status=[int]$res.StatusCode;body=$res.Content.ReadAsStringAsync().GetAwaiter().GetResult()}
        } finally { $res.Dispose() }
    } finally { $req.Dispose() }
}
function Cloud-Json {
    (Wslc-Checked exec $cloud alera-cloud private @args | Out-String | ConvertFrom-Json)
}
function Wait-Observations([long]$After=0) {
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    do {
        $status = Cloud-Json status
        $history = Cloud-Json history
        $live = $status.liveRelay
        if($live.state -eq 'fresh' -and $history.state -eq 'fresh' -and
            $history.lastSampleAt -gt $After -and
            $live.serverResources.residentBytes.value -gt 0 -and
            $null -ne $live.serverResources.cpuPercent.value -and
            $live.serverResources.databaseFreeBytes.value -gt 0 -and
            $live.serverResources.backupFreeBytes.value -gt 0 -and
            $live.serverResources.diagnosticsFreeBytes.value -gt 0 -and
            $live.backupScheduler.successfulChecks -gt 0 -and
            $live.backupScheduler.failureAlert -eq $false){
            return $history
        }
        Start-Sleep -Seconds 1
    } while([DateTime]::UtcNow -lt $deadline)
    throw 'Fresh Linux resource, backup and history observations did not become available'
}
try {
    Wslc-Checked volume create $db | Out-Null
    $dbCreated=$true
    Wslc-Checked volume create $secrets | Out-Null
    $secretsCreated=$true
    Wslc-Checked volume create $backups | Out-Null
    $backupsCreated=$true
    Wslc-Checked volume create $diagnostics | Out-Null
    $diagnosticsCreated=$true
    # Random seed stays inside a disposable volume, never in logs/argv.
    Wslc-Checked run --rm --pull never --volume "${db}:/fixture-db" --volume "${secrets}:/fixture-secrets" --volume "${backups}:/fixture-backups" --volume "${diagnostics}:/fixture-diagnostics" alpine:3.20 sh -ec 'umask 077; head -c 32 /dev/urandom | base64 | tr -- +/ -_ | tr -d = > /fixture-secrets/signing-seed; test $(wc -c < /fixture-secrets/signing-seed) -eq 44; mkdir /fixture-diagnostics/restored; chown -R 65532:65532 /fixture-db /fixture-secrets /fixture-backups /fixture-diagnostics; chmod 700 /fixture-db /fixture-secrets /fixture-backups /fixture-diagnostics /fixture-diagnostics/restored; chmod 600 /fixture-secrets/signing-seed'
    $initialImage = if($PreviousCloudImage){$PreviousCloudImage}else{$CloudImage}
    Wslc-Checked run --rm --pull never @identity @mounts @envArgs $initialImage private init
    # The test password is deliberately a disposable fixture, not a real credential.
    $password = 'disposable-local-fixture-password'
    $accountJson = Wslc-Checked run --rm --pull never @identity @mounts @envArgs --entrypoint /bin/sh $initialImage -c 'echo disposable-local-fixture-password | alera-cloud private local-account-add fixture@example.test'
    $account = ($accountJson | Out-String | ConvertFrom-Json).accountId
    Require (![string]::IsNullOrWhiteSpace($account)) 'Local account creation failed'
    $handler = [Net.Http.HttpClientHandler]::new()
    $handler.UseProxy=$false
    $handler.AllowAutoRedirect=$false
    $http=[Net.Http.HttpClient]::new($handler)
    $http.Timeout=[TimeSpan]::FromSeconds(10)
    Start-Fixture 1 $initialImage
    Wslc-Checked exec $proxy caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
    Wslc-Checked exec --env ALERA_PRIVATE_DOMAIN=alera-smoke.invalid --env 'ALERA_PRIVATE_ALLOWED_CIDRS=127.0.0.1/32 ::1/128' $proxy caddy validate --config /etc/caddy/Caddyfile.https --adapter caddyfile
    Wslc-Checked exec --env ALERA_PRIVATE_TRUSTED_PROXY_IP=192.0.2.1 $proxy caddy validate --config /etc/caddy/Caddyfile.forwarded --adapter caddyfile
    $health=Request GET '/health'
    Require (($health.body|ConvertFrom-Json).storage -eq 'sqlite') 'Unexpected storage backend'
    $key=Request GET '/.well-known/jwks.json'
    Require ($key.status -eq 200) 'JWKS unavailable'
    Require ((Request GET '/v1/mcp').status -eq 404) 'Hosted route exposed'
    Require ((Request GET '/v1/account').status -eq 401) 'Account route unauthenticated'
    $login=@{login='fixture@example.test';password=$password;clientId='wslc-smoke-runtime';clientKind='runtime';deviceName='WSLC smoke'}
    $reply=Request POST '/v1/auth/local/login' $login
    Require ($reply.status -eq 200) "Local login failed: $($reply.status)"
    $token=($reply.body|ConvertFrom-Json).accessToken
    Require (![string]::IsNullOrWhiteSpace($token)) 'Missing access token'
    $doc=@{schemaVersion=1;shared=@{};desktop=@{settings=@{general=@{fixture=('a'*(70*1024))}}};mobile=@{}}
    $publish=@{operationId=[Guid]::NewGuid().ToString();expectedRevision=$null;document=$doc;deviceName='WSLC smoke';summary='Disposable proxy fixture'}
    $reply=Request POST '/v1/configuration' $publish $token
    Require ($reply.status -eq 200) "70 KiB configuration failed: $($reply.status)"
    $revision=$reply.body|ConvertFrom-Json
    Require ($revision.revision -eq 1 -and $revision.document.desktop.settings.general.fixture.Length -eq (70*1024)) 'Configuration readback mismatch'
    $reply=Request GET '/v1/configuration' $null $token
    Require ($reply.status -eq 200 -and ($reply.body|ConvertFrom-Json).head.document.desktop.settings.general.fixture.Length -eq (70*1024)) 'Configuration head mismatch'
    $publish.operationId=[Guid]::NewGuid().ToString()
    $publish.expectedRevision=1
    $doc.desktop.settings.general.fixture='b'*(560*1024)
    $reply=Request POST '/v1/configuration' $publish $token
    Require ($reply.status -eq 413) "Oversize configuration returned $($reply.status), expected 413"
    $login.login='x'*(70*1024)
    $reply=Request POST '/v1/auth/local/login' $login
    Require ($reply.status -eq 413) "Oversize auth returned $($reply.status), expected 413"
    Write-Output 'WSLC_CONFIG_LIMITS_OK: local login, 70 KiB upload, oversized requests rejected'
    Stop-Fixture
    Start-Fixture 2
    Require ((Request GET '/.well-known/jwks.json').body -eq $key.body) 'Signing key changed after recreation'
    $accounts= (Wslc-Checked exec $cloud alera-cloud private accounts | Out-String | ConvertFrom-Json)
    Require (@($accounts).Count -eq 1 -and $accounts[0].id -eq $account) 'Account did not persist'
    $reply=Request GET '/v1/configuration' $null $token
    Require ($reply.status -eq 200 -and ($reply.body|ConvertFrom-Json).head.revision -eq 1) 'Configuration or session did not persist'
    Write-Output 'PRIVATE_WSLC_SMOKE_OK: nonroot, shared loopback, secret isolation, local credentials, config, SQLite persistence, stable JWKS'
    if($PreviousCloudImage){Write-Output 'WSLC_UPGRADE_OK: previous image data and session survived current image startup'}
    $history = Wait-Observations
    Require (@($history.samples).Count -ge 1) 'Missing history sample'
    Require ($history.samples[-1].resources.residentBytes -gt 0) 'Missing historical resident memory'
    $inventory = Cloud-Json backups
    Require ($inventory.completedCount -ge 1 -and $inventory.verification -eq 'completionRecordsOnly') 'Scheduled backup inventory missing'
    Wslc-Checked exec $cloud alera-cloud private dashboard /var/lib/alera-diagnostics/report.html
    $report = Wslc-Checked exec $cloud cat /var/lib/alera-diagnostics/report.html | Out-String
    Require ($report -match 'Process CPU history' -and $report -match 'Backup scheduler health' -and $report -notmatch '<script|https?://') 'Unexpected offline report'
    Require ((Wslc-Checked exec $cloud stat -c '%a' /var/lib/alera-diagnostics/report.html | Out-String).Trim() -eq '600') 'Dashboard permissions mismatch'
    Require ((Request GET '/v1/diagnostics').status -eq 404) 'Diagnostics route exposed'
    $backup = Cloud-Json backup-sqlite /var/lib/alera-backups/manual.sqlite
    $verified = Cloud-Json verify-sqlite-backup /var/lib/alera-backups/manual.sqlite
    Require ($backup.accounts -eq 1 -and $verified.accounts -eq 1 -and $verified.configurationRevisions -eq 1 -and $verified.bytes -gt 0) 'Verified backup content mismatch'
    $lastSampleAt = [long]$history.lastSampleAt
    Write-Output 'WSLC_LINUX_DIAGNOSTICS_OK: native resource observations, history, dashboard, scheduled and manual verified backup'
    Stop-Fixture
    Start-Sleep -Seconds 2
    Start-Fixture 3
    $history = Wait-Observations $lastSampleAt
    Require (@($history.samples).Count -ge 2 -and $history.samples[-1].continuous -eq $false) 'History restart boundary missing'
    Require ((Cloud-Json backups).completedCount -eq $inventory.completedCount) 'Scheduled backup duplicated on restart'
    Write-Output 'WSLC_HISTORY_RESTART_OK: persisted samples, separated process epochs and reused scheduled backup'
    Invoke-RelayTransportSmoke $account $token 'wslc-smoke-runtime'
    Stop-Fixture
    $restored = (Wslc-Checked run --rm --pull never @identity @mounts @envArgs --entrypoint /bin/sh $CloudImage -ec 'ALERA_SQLITE_PATH=/var/lib/alera-cloud/restored.sqlite alera-cloud private restore-sqlite /var/lib/alera-backups/manual.sqlite confirm-offline' | Out-String | ConvertFrom-Json)
    Require ($restored.requiresSignIn -and $restored.requiresDeviceApproval -and $restored.requiresAccountReview -and $restored.configurationRevisions -eq 1) 'Restore report does not require security review'
    Start-Fixture 4 $CloudImage -Restored
    $restoredStatus = Cloud-Json status
    Require ($restoredStatus.database.accounts -eq 1 -and $restoredStatus.database.liveLoginFamilies -eq 0 -and $restoredStatus.database.relayEnabledDevices -eq 0 -and $restoredStatus.database.configurationRevisions -eq 1) 'Restore did not clear auth and approval state'
    Require ((Request GET '/v1/configuration' $null $token).status -eq 401) 'Pre-restore session remained valid'
    $reply = Request POST '/v1/auth/local/login' @{login='fixture@example.test';password=$password;clientId='wslc-smoke-runtime';clientKind='runtime';deviceName='Restored smoke'}
    Require ($reply.status -eq 200) 'Restored local credentials failed'
    $restoredToken = ($reply.body | ConvertFrom-Json).accessToken
    $reply = Request GET '/v1/configuration' $null $restoredToken
    Require ($reply.status -eq 200 -and ($reply.body | ConvertFrom-Json).head.revision -eq 1) 'Restored configuration missing'
    Wslc-Checked exec $cloud test -f /var/lib/alera-cloud/private.sqlite
    Write-Output 'WSLC_RESTORE_OK: new database, retained account and configuration, invalidated sessions and approvals, original preserved'
} catch {
    # These containers are disposable and contain fixture credentials only.
    # Keep the original startup/acceptance failure visible before cleanup.
    Write-Warning ("Fixture failed: " + $_.Exception.Message)
    foreach($name in @($proxy,$cloud)){
        if($name){
            try { & wslc.exe logs --tail 30 $name }
            catch { Write-Warning 'Unable to read fixture container log' }
        }
    }
    throw
} finally {
    if($http){$http.Dispose()}
    # Remove only our uniquely named fixture resources. Never prune.
    $cleanupErrors=0
    foreach($name in @($proxy,$cloud)){
        if($name){& wslc.exe rm --force $name | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    }
    if($secretsCreated){& wslc.exe volume remove $secrets | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    if($backupsCreated){& wslc.exe volume remove $backups | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    if($diagnosticsCreated){& wslc.exe volume remove $diagnostics | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    if($dbCreated){& wslc.exe volume remove $db | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    if($cleanupErrors -ne 0){throw "WSLC fixture cleanup incomplete: $prefix"}
    Write-Output 'WSLC_FIXTURE_CLEANED'
}
