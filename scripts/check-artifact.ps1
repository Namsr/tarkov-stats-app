param([Parameter(Mandatory,Position=0)][string]$Path,[switch]$Signed)
$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Path
$version = (Get-Content Cargo.toml | Select-String '^version = "(\d+\.\d+\.\d+)"$').Matches[0].Groups[1].Value
$info = $file.VersionInfo
if ($info.ProductName.Trim() -cne 'Tarkov Stats' -or $info.ProductVersion.Trim() -cne $version) {
    throw "Unexpected metadata for $($file.Name) $($info.ProductName) $($info.ProductVersion)"
}
if ($env:GITHUB_REF -like 'refs/tags/*' -and $env:GITHUB_REF -cne "refs/tags/v$version") {
    throw 'Version does not match the release tag'
}
if ($Signed) {
    $cert = Get-AuthenticodeSignature -LiteralPath $file.FullName
    if ($cert.Status -ne 'Valid' -or !$cert.TimeStamperCertificate -or
        $env:EXPECTED_SIGNER -notmatch '^[0-9a-f]{64}$' -or
        $cert.SignerCertificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $env:EXPECTED_SIGNER) {
        throw 'Missing timestamp, invalid signature or unexpected signer'
    }
}
Write-Output "Verified $($file.Name) $version"
