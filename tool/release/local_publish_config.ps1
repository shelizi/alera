# Local-only deployment configuration. Do not copy this file's values into
# release manifests, changelogs, published source, or generated archives.
function Get-ReleasePublishConfig {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory=$true)][string]$RepoRoot,
        [hashtable]$Overrides=@{}
    )
    $names=[ordered]@{
        remoteHost='ALERA_RELEASE_REMOTE_HOST'
        remoteDirectory='ALERA_RELEASE_REMOTE_DIRECTORY'
        containerName='ALERA_RELEASE_CONTAINER_NAME'
        containerDirectory='ALERA_RELEASE_CONTAINER_DIRECTORY'
        healthBaseUrl='ALERA_RELEASE_HEALTH_BASE_URL'
        loginRoute='ALERA_RELEASE_LOGIN_ROUTE'
        downloadRoute='ALERA_RELEASE_DOWNLOAD_ROUTE'
    }
    $path=Join-Path $RepoRoot '.alera-release.local.json'
    $local=$null
    if(Test-Path -LiteralPath $path -PathType Leaf){
        try{$local=Get-Content -LiteralPath $path -Raw | ConvertFrom-Json}
        catch{throw 'Invalid local release configuration JSON.'}
        if($null -eq $local -or -not $local.PSObject.Properties['schemaVersion'] -or $local.schemaVersion -ne 1){throw 'Unsupported local release configuration schema.'}
        foreach($property in $local.PSObject.Properties){
            if($property.Name -ne 'schemaVersion' -and -not $names.Contains($property.Name)){throw 'Unexpected local release configuration property.'}
        }
    }
    $result=[ordered]@{}
    foreach($name in $names.Keys){
        $value=''
        if($local -and $local.PSObject.Properties[$name]){$value=[string]$local.PSObject.Properties[$name].Value}
        $envValue=[Environment]::GetEnvironmentVariable($names[$name],'Process')
        if(-not [string]::IsNullOrWhiteSpace($envValue)){$value=$envValue}
        if($Overrides.ContainsKey($name) -and -not [string]::IsNullOrWhiteSpace([string]$Overrides[$name])){$value=[string]$Overrides[$name]}
        if([string]::IsNullOrWhiteSpace($value)){throw "Configure $($names[$name]) or the ignored .alera-release.local.json before publishing."}
        $result[$name]=$value
    }
    # Restrict every interpolated remote argument, not just the archive name.
    # These values are configuration, not shell fragments or credential URLs.
    if($result.remoteHost -notmatch '^(?:[A-Za-z0-9_][A-Za-z0-9_.-]*@)?[A-Za-z0-9][A-Za-z0-9_.-]*$'){throw 'Invalid release SSH host.'}
    if($result.containerName -notmatch '^[A-Za-z0-9][A-Za-z0-9_.-]*$'){throw 'Invalid release container name.'}
    foreach($name in @('remoteDirectory','containerDirectory','loginRoute','downloadRoute')){
        if($result[$name] -notmatch '^/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*$' -or $result[$name] -match '(^|/)\.\.?(/|$)'){throw "Invalid release path field: $name"}
    }
    if($result.healthBaseUrl -notmatch '^https?://[A-Za-z0-9][A-Za-z0-9.-]*(?::[0-9]{1,5})?$'){throw 'Invalid release health endpoint.'}
    try{$null=[uri]$result.healthBaseUrl}catch{throw 'Invalid release health endpoint.'}
    return [pscustomobject]$result
}
