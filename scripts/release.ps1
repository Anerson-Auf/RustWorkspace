#Requires -Version 7.4
param([Parameter(Mandatory)][string]$Binary,[switch]$Publish)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot/.."
$version = (Get-Content Cargo.toml | Select-String '^version = "([0-9.]+)"$').Matches.Groups[1].Value
$tag = "v$version"
$source = Get-Item -LiteralPath $Binary
if ($source.VersionInfo.ProductVersion -notin @($version, "$version.0")) {
    throw "Binary does not match $tag"
}
& "$PSScriptRoot/key.ps1"
New-Item -ItemType Directory -Force dist | Out-Null
$exe = Join-Path $PWD 'dist/RustWorkspace.exe'
Copy-Item -LiteralPath $source.FullName -Destination $exe -Force
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$message = [byte[]]([Text.Encoding]::UTF8.GetBytes("RustWorkspace/$tag`n") + [Convert]::FromHexString($hash))
$rsa = [Security.Cryptography.RSACng]::new([Security.Cryptography.CngKey]::Open('RustWorkspace.update.v1'))
$signature = $rsa.SignData($message,'SHA256',[Security.Cryptography.RSASignaturePadding]::Pkcs1)
$rsa.Dispose()
[IO.File]::WriteAllBytes("$exe.sig",$signature)
Write-Output "$tag  $hash"
if ($Publish) {
    if (git status --porcelain) {throw 'Working tree is dirty'}
    $head = git rev-parse HEAD
    $remote = git ls-remote --tags origin "refs/tags/$tag"
    if (!$remote -or $remote.Split()[0] -ne $head) {throw 'Expected a lightweight tag at HEAD on origin'}
    gh release create $tag $exe "$exe.sig" --verify-tag --title "RustWorkspace $version" --notes-file docs/release.md --repo Anerson-Auf/RustWorkspace
}
