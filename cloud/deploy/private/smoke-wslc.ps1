# Isolated WSLC acceptance for the exact private Cloud/Caddy images.
# Build with wslc build --target private and wslc build -f Dockerfile.private-proxy.
# WSLC has no Compose command or read-only rootfs/security-opt flags: verify
# equivalent loopback networking, UID, mounted secret separation and HTTP
# behavior here; keep smoke.sh for full Linux Compose policy acceptance.
param(
    [Parameter(Mandatory=$true)][string]$CloudImage,
    [Parameter(Mandatory=$true)][string]$ProxyImage
)
$ErrorActionPreference = 'Stop'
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
$dbCreated = $false
$secretsCreated = $false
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
$mounts = @('--volume', "${db}:/var/lib/alera-cloud", '--volume', "${secrets}:/run/secrets/alera:ro")
$identity = @('--user','65532:65532','--cap-drop','ALL','--memory','512m')
function Private-Command {
    Wslc-Checked run --rm --pull never @identity @mounts @envArgs $CloudImage @args
}
function Stop-Fixture {
    if ($script:proxy) {
        Wslc-Checked stop $script:proxy | Out-Null
        $script:proxy = $null
    }
    if ($script:cloud) {
        Wslc-Checked stop $script:cloud | Out-Null
        $script:cloud = $null
    }
}
function Start-Fixture([int]$generation) {
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $c = "$prefix-cloud-$generation"
    Wslc-Checked run --rm --detach --name $c --pull never @identity @mounts @envArgs --publish "127.0.0.1:${port}:8080" $CloudImage private serve | Out-Null
    $script:cloud = $c
    $ready = $false
    for($i=0;$i -lt 40;$i++){
        & wslc.exe exec $c curl -fsS --max-time 3 http://127.0.0.1:6769/health 2>$null | Out-Null
        if($LASTEXITCODE -eq 0){$ready=$true;break}
        Start-Sleep -Seconds 1
    }
    Require $ready 'Cloud loopback health failed'
    $p = "$prefix-proxy-$generation"
    Wslc-Checked run --rm --detach --name $p --pull never --user 65532:65532 --cap-drop ALL --memory 128m --network "container:$c" --entrypoint caddy $ProxyImage run --config /etc/caddy/Caddyfile --adapter caddyfile | Out-Null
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
try {
    Wslc-Checked volume create $db | Out-Null
    $dbCreated=$true
    Wslc-Checked volume create $secrets | Out-Null
    $secretsCreated=$true
    # Random seed stays inside a disposable volume, never in logs/argv.
    Wslc-Checked run --rm --pull never --volume "${db}:/fixture-db" --volume "${secrets}:/fixture-secrets" alpine:3.20 sh -ec 'umask 077; head -c 32 /dev/urandom | base64 | tr -- +/ -_ | tr -d = > /fixture-secrets/signing-seed; test $(wc -c < /fixture-secrets/signing-seed) -eq 44; chown -R 65532:65532 /fixture-db /fixture-secrets; chmod 700 /fixture-db /fixture-secrets; chmod 600 /fixture-secrets/signing-seed'
    Private-Command private init
    # The test password is deliberately a disposable fixture, not a real credential.
    $password = 'disposable-local-fixture-password'
    $accountJson = Wslc-Checked run --rm --pull never @identity @mounts @envArgs --entrypoint /bin/sh $CloudImage -c 'echo disposable-local-fixture-password | alera-cloud private local-account-add fixture@example.test'
    $account = ($accountJson | Out-String | ConvertFrom-Json).accountId
    Require (![string]::IsNullOrWhiteSpace($account)) 'Local account creation failed'
    $handler = [Net.Http.HttpClientHandler]::new()
    $handler.UseProxy=$false
    $handler.AllowAutoRedirect=$false
    $http=[Net.Http.HttpClient]::new($handler)
    $http.Timeout=[TimeSpan]::FromSeconds(10)
    Start-Fixture 1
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
} finally {
    if($http){$http.Dispose()}
    # Remove only our uniquely named fixture resources. Never prune.
    $cleanupErrors=0
    foreach($name in @($proxy,$cloud)){
        if($name){& wslc.exe stop $name | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    }
    if($secretsCreated){& wslc.exe volume remove $secrets | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    if($dbCreated){& wslc.exe volume remove $db | Out-Null; if($LASTEXITCODE -ne 0){$cleanupErrors++}}
    if($cleanupErrors -ne 0){throw "WSLC fixture cleanup incomplete: $prefix"}
    Write-Output 'WSLC_FIXTURE_CLEANED'
}
