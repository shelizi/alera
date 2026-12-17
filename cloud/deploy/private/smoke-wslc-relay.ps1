# Called by smoke-wslc.ps1 inside its disposable loopback fixture only.
# No production hosts, credentials, database writes or test-signed grants.
function Invoke-RelayTransportSmoke([string]$Account, [string]$RuntimeToken, [string]$RuntimeId) {
    $sockets = [Collections.Generic.List[Net.WebSockets.ClientWebSocket]]::new()
    function Relay-Json([string]$path, $body, [string]$token = '') {
        $response = Request POST $path $body $token
        Require ($response.status -eq 200) "Relay API failed: $path ($($response.status))"
        return ($response.body | ConvertFrom-Json)
    }
    function Base64Url([byte[]]$bytes) {
        return [Convert]::ToBase64String($bytes).TrimEnd('=').Replace('+','-').Replace('/','_')
    }
    function Grant-Claims([string]$grant) {
        $part = $grant.Split('.')[1].Replace('-','+').Replace('_','/')
        $part = $part.PadRight($part.Length + ((4-$part.Length%4)%4),'=')
        return ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($part)) | ConvertFrom-Json)
    }
    function Register-Identity([string]$token) {
        $key = New-Object byte[] 32
        $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
        try { $rng.GetBytes($key) } finally { $rng.Dispose() }
        # The relay treats these as opaque fixture public keys. This smoke
        # verifies transport, not X25519 encryption or native UI.
        Relay-Json '/v1/relay/identity' @{publicKey=(Base64Url $key);keyVersion=1} $token | Out-Null
    }
    function New-Grant([string]$token) {
        return (Relay-Json '/v1/relay/grants' @{runtimeId=$RuntimeId} $token).grant
    }
    function Open-Relay([string]$grant) {
        $socket = [Net.WebSockets.ClientWebSocket]::new()
        $sockets.Add($socket)
        $socket.Options.Proxy = $null
        $socket.Options.SetRequestHeader('Authorization',"Bearer $grant")
        $socket.Options.AddSubProtocol('alera-relay-control-v1')
        $uri = [Uri]($script:origin.Replace('http://','ws://') + "/v1/relay/$RuntimeId")
        $deadline = [Threading.CancellationTokenSource]::new(10000)
        try { [void]$socket.ConnectAsync($uri,$deadline.Token).GetAwaiter().GetResult() }
        finally { $deadline.Dispose() }
        Require ($socket.SubProtocol -eq 'alera-relay-control-v1') 'Relay subprotocol negotiation failed'
        return $socket
    }
    function Send-Relay($socket,[byte[]]$bytes) {
        $deadline = [Threading.CancellationTokenSource]::new(5000)
        try { [void]$socket.SendAsync([ArraySegment[byte]]::new($bytes),[Net.WebSockets.WebSocketMessageType]::Binary,$true,$deadline.Token).GetAwaiter().GetResult() }
        finally { $deadline.Dispose() }
    }
    function Read-Relay($socket,[int]$timeout=10000) {
        $deadline = [Threading.CancellationTokenSource]::new($timeout)
        $buffer = New-Object byte[] 65536
        $stream = [IO.MemoryStream]::new()
        try {
            do {
                $result = $socket.ReceiveAsync([ArraySegment[byte]]::new($buffer),$deadline.Token).GetAwaiter().GetResult()
                if($result.MessageType -eq [Net.WebSockets.WebSocketMessageType]::Close){
                    return @{close=[int]$result.CloseStatus;bytes=$null}
                }
                Require ($result.MessageType -eq [Net.WebSockets.WebSocketMessageType]::Binary) 'Unexpected nonbinary relay frame'
                $stream.Write($buffer,0,$result.Count)
                Require ($stream.Length -le 1048576) 'Oversized relay frame'
            } until($result.EndOfMessage)
            return @{close=$null;bytes=$stream.ToArray()}
        } finally { $stream.Dispose(); $deadline.Dispose() }
    }
    function Frame([string]$id,[byte[]]$payload) {
        $name = [Text.Encoding]::UTF8.GetBytes($id)
        return ,([byte[]](@([byte]($name.Length -shr 8),[byte]($name.Length -band 255)) + $name + $payload))
    }
    function Control($socket,$body) {
        Send-Relay $socket ([byte[]](@(0,0) + [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $body -Compress))))
    }
    function Expect-Frame($socket,[byte[]]$expected) {
        $received = Read-Relay $socket
        Require ($null -eq $received.close -and [Convert]::ToBase64String($received.bytes) -eq [Convert]::ToBase64String($expected)) 'Relay payload or routing mismatch'
    }
    function Expect-Close($socket,[int]$code,[int]$timeout=10000) {
        $received = Read-Relay $socket $timeout
        Require ($null -ne $received.close -and $received.close -eq $code) "Expected relay close $code, received $($received.close)"
    }
    function Wait-Peers([int]$runtimes,[int]$mobiles,[int]$ready) {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        do {
            $live=(Cloud-Json status).liveRelay
            if($live.state -eq 'fresh' -and $live.registeredRuntimes -eq $runtimes -and $live.registeredMobileConnections -eq $mobiles -and $live.readyMobileConnections -eq $ready){
                return $live
            }
            Start-Sleep -Milliseconds 250
        } while([DateTime]::UtcNow -lt $deadline)
        throw 'Expected live Relay peer counts did not appear'
    }
    function Enroll-Mobile([string]$id) {
        $code = (Relay-Json '/v1/mobile/enrollments' @{runtimeId=$RuntimeId;deviceId=$id;deviceName=$id} $RuntimeToken).code
        $redeem = @{code=$code;deviceId=$id;deviceName=$id}
        $session = Relay-Json '/v1/mobile/enrollments/redeem' $redeem
        $replay = Request POST '/v1/mobile/enrollments/redeem' $redeem
        Require ($replay.status -eq 400 -or $replay.status -eq 401 -or $replay.status -eq 403) 'Consumed pairing code was not rejected'
        Require ($session.runtimeId -eq $RuntimeId -and $session.client.id -eq $id) 'Pairing identity mismatch'
        Register-Identity $session.accessToken
        $denied = Request POST '/v1/relay/grants' @{runtimeId=$RuntimeId} $session.accessToken
        Require ($denied.status -eq 403 -or $denied.status -eq 404) 'Unapproved mobile obtained relay grant'
        Cloud-Json device-policy $Account mobile $id relay | Out-Null
        return $session
    }
    function Connect-Mobile($runtime,[string]$id,[string]$grant) {
        $mobile = Open-Relay $grant
        $hello = Frame $id ([byte[]](1,0,255,17))
        Send-Relay $mobile $hello
        Expect-Frame $runtime $hello
        $claims = Grant-Claims $grant
        Control $runtime @{type='peer.ready';clientId=$id;connectionId=$claims.jti}
        $reply = Frame $id ([byte[]](2,128,0,42))
        Send-Relay $runtime $reply
        Expect-Frame $mobile $reply
        return $mobile
    }
    function Renew-Relay($socket,[string]$oldGrant,[string]$token,[int]$id) {
        # Expiry is second-granular: require a strictly later real signed grant.
        $oldExpiry = (Grant-Claims $oldGrant).exp
        $deadline = [DateTime]::UtcNow.AddSeconds(6)
        do {
            $grant=New-Grant $token
            if((Grant-Claims $grant).exp -gt $oldExpiry){break}
            Start-Sleep -Milliseconds 1100
        } while([DateTime]::UtcNow -lt $deadline)
        Require ((Grant-Claims $grant).exp -gt $oldExpiry) 'Renewal did not extend lease'
        Control $socket @{type='auth.renew';id=$id;grant=$grant}
        $ack = Read-Relay $socket
        Require ($null -eq $ack.close -and $ack.bytes.Length -gt 2 -and $ack.bytes[0] -eq 0 -and $ack.bytes[1] -eq 0) 'Missing renewal control response'
        $value = [Text.Encoding]::UTF8.GetString($ack.bytes,2,$ack.bytes.Length-2) | ConvertFrom-Json
        Require ($value.type -eq 'auth.renewed' -and $value.id -eq $id -and $value.expiresAt -eq (Grant-Claims $grant).exp) 'Invalid renewal acknowledgement'
        return $grant
    }
    try {
        Register-Identity $RuntimeToken
        $denied = Request POST '/v1/relay/grants' @{runtimeId=$RuntimeId} $RuntimeToken
        Require ($denied.status -eq 403 -or $denied.status -eq 404) 'Unapproved runtime obtained relay grant'
        Cloud-Json device-policy $Account runtime $RuntimeId relay | Out-Null
        $a='wslc-smoke-mobile-a'
        $b='wslc-smoke-mobile-b'
        $sessionA=Enroll-Mobile $a
        $sessionB=Enroll-Mobile $b
        $discovery=Request GET '/v1/mobile/runtimes' $null $sessionA.accessToken
        Require ($discovery.status -eq 200 -and @((($discovery.body | ConvertFrom-Json).runtimes) | Where-Object {$_.id -eq $RuntimeId}).Count -eq 0) 'Offline runtime incorrectly discovered'
        $runtimeGrant=New-Grant $RuntimeToken
        $runtime=Open-Relay $runtimeGrant
        Wait-Peers 1 0 0 | Out-Null
        $discovery=Request GET '/v1/mobile/runtimes' $null $sessionA.accessToken
        Require ($discovery.status -eq 200 -and @((($discovery.body | ConvertFrom-Json).runtimes) | Where-Object {$_.id -eq $RuntimeId}).Count -eq 1) 'Approved runtime not discovered'
        Write-Output 'WSLC_RELAY_PAIRING_OK: real enrollment, replay rejection, explicit approval and discovery'
        $grantA=New-Grant $sessionA.accessToken
        $grantB=New-Grant $sessionB.accessToken
        $mobileA=Connect-Mobile $runtime $a $grantA
        $mobileB=Connect-Mobile $runtime $b $grantB
        $live=Wait-Peers 1 2 2
        Require ($live.liveWebSocketCount -eq 3) 'Three concurrent sockets expected'
        # Interleave distinct binary payloads. Each recipient must receive
        # only its own frame; any leaked frame fails the next exact read.
        for($i=0;$i -lt 16;$i++){
            $payloadA=Frame $a ([byte[]](0,255,$i,128))
            $payloadB=Frame $b ([byte[]](255,0,$i,64))
            Send-Relay $runtime $payloadA
            Send-Relay $runtime $payloadB
            Expect-Frame $mobileB $payloadB
            Expect-Frame $mobileA $payloadA
            Send-Relay $mobileA $payloadA
            Send-Relay $mobileB $payloadB
            $first=Read-Relay $runtime
            $second=Read-Relay $runtime
            Require ($null -eq $first.close -and $null -eq $second.close) 'Runtime disconnected during roundtrip'
            $actual=@([Convert]::ToBase64String($first.bytes),[Convert]::ToBase64String($second.bytes)) | Sort-Object
            $expected=@([Convert]::ToBase64String($payloadA),[Convert]::ToBase64String($payloadB)) | Sort-Object
            Require (($actual -join ',') -eq ($expected -join ',')) 'Concurrent upstream frames lost or crossed'
        }
        Write-Output 'WSLC_RELAY_MULTIPEER_OK: two simultaneous mobile peers, 64 exact binary deliveries'
        $runtimeRenewed=Renew-Relay $runtime $runtimeGrant $RuntimeToken 1
        $renewedA=Renew-Relay $mobileA $grantA $sessionA.accessToken 2
        $probe=Frame $a ([byte[]](7,0,255))
        Send-Relay $runtime $probe
        Expect-Frame $mobileA $probe
        $live=Wait-Peers 1 2 2
        # Live status is sampled; explicitly wait for both real acknowledgements.
        $deadline=[DateTime]::UtcNow.AddSeconds(15)
        while($live.transport.totals.renewalAcknowledged -lt 2){
            Require ([DateTime]::UtcNow -lt $deadline) 'Renewal metrics did not become visible'
            Start-Sleep -Milliseconds 250
            $live=Wait-Peers 1 2 2
        }
        Require ($live.transport.totals.renewalFailed -eq 0) 'Unexpected renewal failure'
        Write-Output 'WSLC_RELAY_RENEW_OK: runtime and mobile renewed in place with signed later leases'
        $replacementGrant=New-Grant $sessionA.accessToken
        $replacement=Open-Relay $replacementGrant
        Expect-Close $mobileA 4001
        Expect-Frame $runtime (Frame $a ([byte[]]@()))
        $hello=Frame $a ([byte[]](9,1,255))
        Send-Relay $replacement $hello
        Expect-Frame $runtime $hello
        Control $runtime @{type='peer.close';clientId=$a;connectionId=(Grant-Claims $grantA).jti;code=4004}
        Control $runtime @{type='peer.ready';clientId=$a;connectionId=(Grant-Claims $replacementGrant).jti}
        Send-Relay $runtime $probe
        Expect-Frame $replacement $probe
        # Abrupt transport loss, without a graceful WebSocket close.
        $runtime.Abort()
        Expect-Close $replacement 4002
        Expect-Close $mobileB 4002
        Wait-Peers 0 0 0 | Out-Null
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $runtime=Open-Relay (New-Grant $RuntimeToken)
        Wait-Peers 1 0 0 | Out-Null
        $reconnectedA=Connect-Mobile $runtime $a (New-Grant $sessionA.accessToken)
        $reconnectedB=Connect-Mobile $runtime $b (New-Grant $sessionB.accessToken)
        $clock.Stop()
        Wait-Peers 1 2 2 | Out-Null
        Write-Output ("WSLC_RELAY_RECOVERY_OK: replacement, stale control isolation, abrupt runtime loss and fresh handshake; fixture recovery {0} ms" -f $clock.ElapsedMilliseconds)
        Cloud-Json device-revoke $Account mobile $a | Out-Null
        Expect-Close $reconnectedA 4003 12000
        Expect-Frame $runtime (Frame $a ([byte[]]@()))
        $probe=Frame $b ([byte[]](5,1,254))
        Send-Relay $runtime $probe
        Expect-Frame $reconnectedB $probe
        $denied=Request POST '/v1/relay/grants' @{runtimeId=$RuntimeId} $sessionA.accessToken
        Require ($denied.status -eq 401 -or $denied.status -eq 403 -or $denied.status -eq 404) 'Revoked device still obtained a grant'
        $live=Wait-Peers 1 1 1
        Require ($live.transport.totals.admittedRuntimes -eq 2 -and $live.transport.totals.admittedMobiles -eq 5 -and $live.transport.totals.renewalAcknowledged -eq 2) 'Relay admission/renewal counter mismatch'
        Write-Output 'WSLC_RELAY_REVOKE_OK: live revocation, blocked grant, unaffected other peer, aggregate counters'
    } finally {
        foreach($socket in $sockets){$socket.Abort();$socket.Dispose()}
    }
    Wait-Peers 0 0 0 | Out-Null
}
