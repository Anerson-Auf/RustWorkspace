# Run once on the Windows machine that publishes releases.
$ErrorActionPreference = 'Stop'
$name = 'RustWorkspace.update.v1'
$keyPath = Join-Path $PSScriptRoot '../assets/update.der'
if (!(Test-Path $keyPath) -and ![Security.Cryptography.CngKey]::Exists($name)) {
    $options = [Security.Cryptography.CngKeyCreationParameters]::new()
    $options.KeyUsage = [Security.Cryptography.CngKeyUsages]::Signing
    $options.ExportPolicy = [Security.Cryptography.CngExportPolicies]::None
    $options.Parameters.Add([Security.Cryptography.CngProperty]::new('Length',[BitConverter]::GetBytes(3072),0))
    $key = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::Rsa,$name,$options)
    $key.Dispose()
}
$rsa = [Security.Cryptography.RSACng]::new([Security.Cryptography.CngKey]::Open($name))
$public = $rsa.ExportRSAPublicKey()
if (Test-Path $keyPath) {
    if ([Convert]::ToHexString([IO.File]::ReadAllBytes($keyPath)) -ne [Convert]::ToHexString($public)) {
        throw 'Public key mismatch'
    }
} else {
    [IO.File]::WriteAllBytes($keyPath,$public)
}
$rsa.Dispose()
