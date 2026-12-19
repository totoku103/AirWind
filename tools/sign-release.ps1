param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{40}$')][string]$CertificateThumbprint,
    [Parameter(Mandatory)][ValidatePattern('^https?://')][string]$TimestampServer
)
$ErrorActionPreference = 'Stop'
$signingFile = (Resolve-Path -LiteralPath $Path).Path
if ([IO.Path]::GetExtension($signingFile) -ne '.exe') { throw 'Only the release EXE may be signed.' }
$signingCertificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint" -ErrorAction Stop
if (-not $signingCertificate.HasPrivateKey -or $signingCertificate.NotAfter -le (Get-Date)) {
    throw 'A current certificate with an accessible private key is required.'
}
if ('1.3.6.1.5.5.7.3.3' -notin $signingCertificate.EnhancedKeyUsageList.ObjectId) {
    throw 'Certificate does not permit code signing.'
}
$signingResult = Set-AuthenticodeSignature -LiteralPath $signingFile -Certificate $signingCertificate -HashAlgorithm SHA256 -TimestampServer $TimestampServer
if ($signingResult.Status -ne 'Valid' -or -not $signingResult.TimeStamperCertificate) {
    throw 'A valid, timestamped Authenticode signature was not produced. Do not release this candidate.'
}
$signingCheck = Get-AuthenticodeSignature -LiteralPath $signingFile
if ($signingCheck.Status -ne 'Valid' -or $signingCheck.SignerCertificate.Thumbprint -ne $CertificateThumbprint) {
    throw 'Signature verification failed.'
}
Write-Output 'Release EXE signed and verified. No private key was exported.'
