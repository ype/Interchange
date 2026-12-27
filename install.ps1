# Install Interchange on Windows. Downloads the latest release, checks it
# against its published checksum, and adds one file to your PATH.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$url = if ($env:INTERCHANGE_URL) { $env:INTERCHANGE_URL } else { 'https://github.com/ype/Interchange/releases/latest/download' }
$dir = if ($env:INTERCHANGE_DIR) { $env:INTERCHANGE_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\Interchange' }
# Windows on Arm runs this build too.
$file = 'interchange-x86_64-pc-windows-msvc.zip'

$tmp = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid())
New-Item -ItemType Directory $tmp | Out-Null
try {
    Invoke-WebRequest "$url/$file" -OutFile "$tmp\$file" -UseBasicParsing
    Invoke-WebRequest "$url/SHA256SUMS" -OutFile "$tmp\SHA256SUMS" -UseBasicParsing
    $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_.EndsWith("  $file") }
    $actual = (Get-FileHash "$tmp\$file" -Algorithm SHA256).Hash
    if (-not $line -or $line.Split(' ')[0] -ne $actual) {
        throw "The download doesn't match its checksum, so nothing was installed."
    }
    Expand-Archive "$tmp\$file" $tmp
    New-Item -ItemType Directory $dir -Force | Out-Null
    Move-Item "$tmp\interchange.exe" "$dir\interchange.exe" -Force
} finally {
    Remove-Item $tmp -Recurse -Force
}

Write-Host "Installed $(& "$dir\interchange.exe" --version) in $dir"
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($path -split ';') -notcontains $dir) {
    [Environment]::SetEnvironmentVariable('Path', "$path;$dir".TrimStart(';'), 'User')
    Write-Host 'Added it to your PATH. Open a new terminal to use it.'
}
