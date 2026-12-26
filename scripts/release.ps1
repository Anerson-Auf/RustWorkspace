#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName='Local')]
param(
    [Parameter(Mandatory,ParameterSetName='Local')][string]$Binary,
    [Parameter(Mandatory,ParameterSetName='Actions')][string]$Candidate,
    [switch]$Publish
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot/.."
$version = (Get-Content Cargo.toml | Select-String '^version = "([0-9.]+)"$').Matches.Groups[1].Value
$tag = "v$version"
$fromActions = $PSCmdlet.ParameterSetName -eq 'Actions'
if ($fromActions) {
    $head = git rev-parse HEAD
    if ((Get-Content -LiteralPath "$Candidate/commit.txt" -Raw).Trim() -cne $head) {
        throw 'Candidate does not match HEAD'
    }
    $Binary = Join-Path $Candidate 'RustWorkspace.exe'
}
$source = Get-Item -LiteralPath $Binary
if ($source.VersionInfo.ProductVersion -notin @($version, "$version.0")) {
    throw "Binary does not match $tag"
}
New-Item -ItemType Directory -Force dist | Out-Null
$exe = Join-Path $PWD 'dist/RustWorkspace.exe'
Copy-Item -LiteralPath $source.FullName -Destination $exe -Force
if ($fromActions) {
    $setup = Join-Path $PWD 'dist/RustWorkspace-setup.exe'
    Copy-Item -LiteralPath "$Candidate/RustWorkspace-setup.exe" -Destination $setup -Force
    $repo = 'Anerson-Auf/RustWorkspace'
    foreach ($file in $exe,$setup) {
        gh attestation verify $file --repo $repo --source-ref "refs/tags/$tag" --source-digest $head --signer-workflow "$repo/.github/workflows/windows-candidate.yml" --deny-self-hosted-runners
        if ($LASTEXITCODE) { throw 'The downloaded build could not be verified' }
    }
} else {
    $setup = (& "$PSScriptRoot/package.ps1" -Binary $exe).FullName
}
& "$PSScriptRoot/key.ps1"
$rsa = [Security.Cryptography.RSACng]::new([Security.Cryptography.CngKey]::Open('RustWorkspace.update.v1'))
foreach ($file in $exe,$setup) {
    $purpose = if ($file -eq $exe) { 'RustWorkspace' } else { 'RustWorkspace/setup' }
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    $message = [byte[]]([Text.Encoding]::UTF8.GetBytes("$purpose/$tag`n") + [Convert]::FromHexString($hash))
    $signature = $rsa.SignData($message,'SHA256',[Security.Cryptography.RSASignaturePadding]::Pkcs1)
    [IO.File]::WriteAllBytes("$file.sig",$signature)
    Write-Output "$tag  $file  $hash"
}
$rsa.Dispose()
if ($Publish) {
    if (git status --porcelain) {throw 'Working tree is dirty'}
    $head = git rev-parse HEAD
    $remote = git ls-remote --tags origin "refs/tags/$tag"
    if (!$remote -or $remote.Split()[0] -ne $head) {throw 'Expected a lightweight tag at HEAD on origin'}
    gh release create $tag $setup "$setup.sig" $exe "$exe.sig" --verify-tag --title "RustWorkspace $version" --notes-file docs/release.md --repo Anerson-Auf/RustWorkspace
}
