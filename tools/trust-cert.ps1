# Доверие к своей подписи IP Scanner на этом компьютере Windows.
# Запуск (PowerShell, из папки с файлами):
#   powershell -ExecutionPolicy Bypass -File .\trust-cert.ps1
# Для всех пользователей компьютера (от администратора):
#   powershell -ExecutionPolicy Bypass -File .\trust-cert.ps1 -Machine
#
# Ставит сертификат ip-scanner-codesign.cer в «Доверенные корневые центры»
# и «Доверенные издатели». Windows один раз спросит подтверждение для корневого.
# Убрать: certmgr.msc → найти «Jeekkaaaa (IP Scanner)» в обоих разделах → удалить.
param([switch]$Machine)

$ErrorActionPreference = 'Stop'
$cer = Join-Path $PSScriptRoot 'ip-scanner-codesign.cer'
if (-not (Test-Path $cer)) { throw "Нет файла $cer — положите его рядом со скриптом." }

$expected = 'AC4AAA25DB35EEB7550F41842FEBD00F1000EE64'
$cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $cer
if ($cert.Thumbprint -ne $expected) { throw "Отпечаток не совпадает: $($cert.Thumbprint). Файл подменён?" }

$scope = if ($Machine) { 'LocalMachine' } else { 'CurrentUser' }
foreach ($store in 'Root', 'TrustedPublisher') {
    Import-Certificate -FilePath $cer -CertStoreLocation "Cert:\$scope\$store" | Out-Null
    Write-Host "Добавлен в $scope\$store"
}

$exe = Join-Path $PSScriptRoot 'ip-scanner.exe'
if (Test-Path $exe) {
    $sig = Get-AuthenticodeSignature $exe
    Write-Host "Подпись ip-scanner.exe: $($sig.Status) ($($sig.SignerCertificate.Subject))"
}
