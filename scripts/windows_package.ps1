param([Parameter(Mandatory)][string]$Target)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$arch = switch ($Target) {
  'x86_64-pc-windows-msvc' { 'x64' }
  'aarch64-pc-windows-msvc' { 'arm64' }
  default { throw "Unsupported Windows target: $Target" }
}
$version = python -c "import tomllib; print(tomllib.load(open('Cargo.toml','rb'))['package']['version'])"
# File components with a registry key path require an explicit stable GUID.
# Keep architectures distinct because their executables are different components.
$filesGuid = if ($arch -eq 'arm64') { '36E3A530-99A0-4B8C-9ECF-7E53CF419A5B' } else { '92095B38-6F6A-45F6-A2F3-2E5B1B7955A4' }
$msiVersion = ($version -split '-')[0]
$stage = Join-Path ([IO.Path]::GetTempPath()) ("dutop-windows-$arch-" + [guid]::NewGuid().ToString('N'))
$output = Join-Path $PWD 'dist/windows'
New-Item -ItemType Directory -Force $output | Out-Null
python scripts/windows_package.py stage --binary "target/$Target/release/dutop-desktop.exe" --target $Target --output $stage
dotnet tool install wix --tool-path .wix --version 4.0.6
& ./.wix/wix.exe extension add WixToolset.UI.wixext/4.0.6
$stem = "dutop-desktop-$version-$Target"
& ./.wix/wix.exe build packaging/windows/dutop.wxs -arch $arch -ext WixToolset.UI.wixext -d "Version=$msiVersion" -d "Stage=$stage" -d "DesktopFilesGuid=$filesGuid" -o "$output/$stem.msi"
python scripts/windows_package.py zip --stage $stage --output "$output/$stem.zip"
$lines = @('msi', 'zip') | ForEach-Object {
    $name = "$stem.$_"
    $hash = (Get-FileHash "$output/$name" -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name"
}
[IO.File]::WriteAllText("$output/SHA256SUMS", ($lines -join "`n") + "`n")
