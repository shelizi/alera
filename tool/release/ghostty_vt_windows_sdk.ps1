# Official Ghostty VT 1.0.2 Windows x64 SDK. The archive signature and
# signed trusted comment were verified with Ghostty's published minisign
# Ed25519 public key; pin the archive and each distributed member here.
# https://lib.ghostty.org/vt/installing.html
# No downloads, PATH lookup or unverified DLLs during packaging.
$script:GhosttyVtVersion = '1.0.2'
$script:GhosttyVtArchiveSha = 'f16ec4c167631e7feb24b9793d1f4b8e9b922e959c900dee984b111bb94a8fa8'
$script:GhosttyVtRoot = 'ghostty-vt-1.0.2-x86_64-windows-gnu'
$script:GhosttyVtMembers = @(
    @{relative='lib/ghostty-vt.lib'; name='ghostty-vt.lib'; size=57268; sha256='718a83dc52aeb5a4b4638c4fedee6010956783a4c2b28151d39729f0c1c2b227'},
    @{relative='bin/ghostty-vt.dll'; name='ghostty-vt.dll'; size=2574336; sha256='45e329af07f076808694cb82aea44495a7bf72cba94d7217b288a2b7dedf29f3'},
    @{relative='bin/ghostty-vt.pdb'; name='ghostty-vt.pdb'; size=8327168; sha256='c44c40706ef7c4d845747e8103a9d7e36362c0f77288a76f108407350d7cd72c'},
    @{relative='LICENSE'; name='ghostty-vt-LICENSE.txt'; size=1097; sha256='386211873e5b7a02f663ae4d7adf96285999f91608f8f9f31fecfd0f4095e6f1'}
)

function Assert-GhosttyVtMember([string]$Path, $Member) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf) -or
        (Get-Item -LiteralPath $Path).Length -ne [long]$Member.size -or
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Member.sha256) {
        throw "Ghostty VT pinned member mismatch: $($Member.name)"
    }
}

function Resolve-GhosttyVtArchive([string]$Archive) {
    $zipPath=(Resolve-Path -LiteralPath $Archive -ErrorAction Stop).Path
    if ((Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash -ne $script:GhosttyVtArchiveSha) {
        throw 'Ghostty VT official SDK archive SHA256 mismatch'
    }
    return $zipPath
}

# Create a private, verified import-library directory from the pinned ZIP.
# Never trust an existing extracted SDK or a caller's PATH/GHOSTTY_VT_LIB_DIR.
function New-GhosttyVtImportDirectory([string]$Archive, [string]$Directory) {
    $zipPath=Resolve-GhosttyVtArchive $Archive
    $dir=[IO.Path]::GetFullPath($Directory)
    if(Test-Path -LiteralPath $dir){throw 'Ghostty import directory already exists'}
    $member=$script:GhosttyVtMembers | Where-Object {$_.name -eq 'ghostty-vt.lib'}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip=[IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        $entries=@($zip.Entries | Where-Object {$_.FullName -ceq ($script:GhosttyVtRoot+'/'+$member.relative)})
        if($entries.Count -ne 1 -or $entries[0].Length -ne $member.size){throw 'Ghostty import library missing or incorrect'}
        [void][IO.Directory]::CreateDirectory($dir)
        $dest=Join-Path $dir $member.name
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0],$dest,$false)
        Assert-GhosttyVtMember $dest $member
        return $dir
    } finally {$zip.Dispose()}
}

# Ghostty previews are local-only and cannot reuse a normal publisher
# receipt or overwrite a production artifact, even for the same commit.
function Get-GhosttyPreviewIdentity([string]$Commit,[string]$Archive,[bool]$LocalOnly,[string]$Replacement,[bool]$DefaultVisible=$false) {
    if($Commit -notmatch '^[a-f0-9]{40}$'){throw 'Invalid Ghostty preview source'}
    if(-not $Archive){if($DefaultVisible){throw 'Ghostty default preview requires pinned SDK archive'};return $null}
    if(-not $LocalOnly -or $Replacement){throw 'Ghostty preview requires -NoPublish and cannot replace an existing archive'}
    $path=Resolve-GhosttyVtArchive $Archive
    $short=$Commit.Substring(0,12)
    $suffix=if($DefaultVisible){'-default'}else{''}
    return [pscustomobject]@{
        archive=$path
        version="gpui-$short-ghostty-$script:GhosttyVtVersion$suffix"
        name="AleraNative-Ghostty-Final-Link-Kit-$short-$script:GhosttyVtVersion$suffix.zip"
        cacheSuffix="-ghostty-$script:GhosttyVtVersion-$($script:GhosttyVtArchiveSha.Substring(0,16))$suffix"
        selection=if($DefaultVisible){'default-preview'}else{'opt-in'}
        feature=if($DefaultVisible){'ghostty-vt-default-preview'}else{'ghostty-vt-experiment'}
    }
}

function Copy-GhosttyVtRuntime([string]$Archive, [string]$Destination, [ValidateSet('opt-in','default-preview')][string]$Selection='opt-in') {
    $zipPath=Resolve-GhosttyVtArchive $Archive
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip=[IO.Compression.ZipFile]::OpenRead($zipPath)
    $created=[Collections.Generic.List[string]]::new()
    try {
        foreach ($member in $script:GhosttyVtMembers) {
            $entries=@($zip.Entries | Where-Object {$_.FullName -ceq ($script:GhosttyVtRoot+'/'+$member.relative)})
            if ($entries.Count -ne 1 -or $entries[0].Length -ne $member.size) {
                throw "Ghostty VT SDK member missing or incorrect: $($member.relative)"
            }
            # Import library is already linked/exported. Only runtime files
            # and redistribution notice belong beside the executable.
            if ($member.name -eq 'ghostty-vt.lib') {continue}
            $dest=Join-Path $Destination $member.name
            if (Test-Path -LiteralPath $dest) {throw "Ghostty VT output already exists: $($member.name)"}
            $output=[IO.File]::Open($dest,[IO.FileMode]::CreateNew)
            $created.Add($dest)
            try {
                $input=$entries[0].Open()
                try {$input.CopyTo($output)} finally {$input.Dispose()}
            } finally {$output.Dispose()}
            Assert-GhosttyVtMember $dest $member
        }
        return [ordered]@{
            version=$script:GhosttyVtVersion
            archiveSha256=$script:GhosttyVtArchiveSha
            dllSha256=($script:GhosttyVtMembers | Where-Object {$_.name -eq 'ghostty-vt.dll'}).sha256
            dll='ghostty-vt.dll'
            symbols='ghostty-vt.pdb'
            license='ghostty-vt-LICENSE.txt'
            selection=$Selection
        }
    } catch {
        foreach ($path in $created) {Remove-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue}
        throw
    } finally {$zip.Dispose()}
}

# Verify the signed-version runtime files and import library from the
# actual archive, not just untrusted manifest claims. Only used for an
# explicitly selected local preview; normal publisher rejects its identity.
function Assert-GhosttyVtKitArchive($Archive, $Metadata, [ValidateSet('opt-in','default-preview')][string]$ExpectedSelection='opt-in') {
    if($Metadata.version -ne $script:GhosttyVtVersion -or
        $Metadata.archiveSha256 -ne $script:GhosttyVtArchiveSha -or
        $Metadata.dll -cne 'ghostty-vt.dll' -or $Metadata.symbols -cne 'ghostty-vt.pdb' -or
        $Metadata.license -cne 'ghostty-vt-LICENSE.txt' -or $Metadata.selection -cne $ExpectedSelection){
        throw 'Ghostty VT preview metadata mismatch'
    }
    $dll=$script:GhosttyVtMembers | Where-Object {$_.name -eq 'ghostty-vt.dll'}
    if($Metadata.dllSha256 -ne $dll.sha256){throw 'Ghostty VT DLL metadata hash mismatch'}
    $entries=Get-DesktopZipEntries $Archive
    $hashes=Read-DesktopZipJson $entries['sha256sums.json']
    $records=@($hashes.files)
    foreach($member in $script:GhosttyVtMembers){
        $paths=if($member.name -eq 'ghostty-vt.lib'){
            @($entries.Keys | Where-Object {$_ -match '(?i)^inputs/.+/ghostty-vt\.lib$'})
        }else{@($member.name)}
        if(-not @($paths).Count){throw 'Ghostty VT preview import library missing'}
        foreach($path in $paths){
            $entry=$entries[$path]
            $record=@($records | Where-Object {$_.path -ceq $path})
            if($null -eq $entry -or $entry.Length -ne $member.size -or
                (Get-DesktopEntryHash $entry) -ne $member.sha256 -or
                $record.Count -ne 1 -or $record[0].sha256 -ne $member.sha256 -or $record[0].size -ne $member.size){
                throw "Ghostty VT kit member mismatch: $path"
            }
        }
    }
}

# Parse the actual x64 PE import directory, not arbitrary filename strings
# embedded in executable data. No toolchain dependency for preview packing.
function Get-NativePeImports([string]$Path) {
    $reader=[IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        $stream=$reader.BaseStream
        $length=$stream.Length
        if ($length -lt 256 -or $reader.ReadUInt16() -ne 0x5a4d) {throw 'Invalid Native PE executable'}
        $stream.Position=0x3c
        $pe=$reader.ReadUInt32()
        if ([long]$pe+24 -gt $length) {throw 'Invalid PE header offset'}
        $stream.Position=$pe
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {throw 'Expected Native x64 PE executable'}
        $sections=$reader.ReadUInt16()
        if ($sections -lt 1 -or $sections -gt 96) {throw 'Invalid PE section count'}
        $stream.Position=[long]$pe+20
        $optionalSize=$reader.ReadUInt16()
        $opt=[long]$pe+24
        if ($optionalSize -lt 128 -or $opt+$optionalSize+40*$sections -gt $length) {throw 'Invalid PE optional header'}
        $stream.Position=$opt
        if ($reader.ReadUInt16() -ne 0x20b) {throw 'Expected PE32+'}
        $stream.Position=$opt+108
        if ($reader.ReadUInt32() -lt 2) {return @()}
        $stream.Position=$opt+120
        $importRva=$reader.ReadUInt32()
        $importSize=$reader.ReadUInt32()
        if ($importRva -eq 0 -and $importSize -eq 0) {return @()}
        if ($importRva -eq 0 -or $importSize -lt 20 -or $importSize -gt 1048576) {throw 'Invalid PE import directory'}
        $table=@()
        for ($i=0;$i -lt $sections;$i++) {
            $stream.Position=$opt+$optionalSize+40*$i+12
            $va=$reader.ReadUInt32()
            $rawSize=$reader.ReadUInt32()
            $raw=$reader.ReadUInt32()
            if ([long]$raw+$rawSize -gt $length) {throw 'Invalid PE raw section'}
            $table+=@([pscustomobject]@{va=[long]$va;size=[long]$rawSize;raw=[long]$raw})
        }
        $map={
            param([long]$Rva,[long]$Bytes)
            $found=@($table | Where-Object {$Rva -ge $_.va -and $Rva+$Bytes -le $_.va+$_.size})
            if ($found.Count -ne 1) {throw 'PE import RVA outside one raw section'}
            return ($found[0].raw+$Rva-$found[0].va)
        }
        $imports=[Collections.Generic.List[string]]::new()
        $foundTerminator=$false
        for ($i=0;$i+20 -le $importSize;$i+=20) {
            $stream.Position=& $map ([long]$importRva+$i) 20
            $entry=@(for($n=0;$n -lt 5;$n++){$reader.ReadUInt32()})
            if (-not @($entry | Where-Object {$_ -ne 0}).Count) {$foundTerminator=$true;break}
            if ($entry[3] -eq 0) {throw 'Invalid PE import name'}
            $bytes=[Collections.Generic.List[byte]]::new()
            $terminated=$false
            for ($j=0;$j -lt 256;$j++) {
                $stream.Position=& $map ([long]$entry[3]+$j) 1
                $ch=$reader.ReadByte()
                if ($ch -eq 0) {$terminated=$true;break}
                if ($ch -lt 32 -or $ch -gt 126) {throw 'Invalid PE import name byte'}
                $bytes.Add($ch)
            }
            if (-not $terminated -or $bytes.Count -eq 0) {throw 'Unterminated PE import name'}
            $imports.Add([Text.Encoding]::ASCII.GetString($bytes.ToArray()))
        }
        if (-not $foundTerminator) {throw 'Unterminated PE import directory'}
        return $imports.ToArray()
    } finally {$reader.Dispose()}
}
