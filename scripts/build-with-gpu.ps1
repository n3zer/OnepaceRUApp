$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$runtime = Join-Path $repoRoot 'models/onnxruntime-1.24.2-x86_64'
$ffmpegDir = Join-Path $repoRoot 'models/ffmpeg'
$stagingDir = Join-Path $repoRoot 'apps/desktop/src-tauri/resources'

function Get-ArchiveSha256($Path) {
    $stream = [IO.File]::OpenRead($Path)
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        return [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-', '')
    } finally {
        $algorithm.Dispose()
        $stream.Dispose()
    }
}

function Test-RealBinary($Path, [long]$MinBytes = 1048576) {
    (Test-Path -LiteralPath $Path -PathType Leaf) -and ((Get-Item -LiteralPath $Path).Length -ge $MinBytes)
}

function Install-Libmpv {
    if ($env:ONEPACE_LIBMPV_PATH -and (Test-RealBinary $env:ONEPACE_LIBMPV_PATH)) { return }
    $repo = Split-Path -Parent $PSScriptRoot
    $mpvRuntime = Join-Path $repo 'models/mpv'
    $target = Join-Path $mpvRuntime 'libmpv-2.dll'
    if (Test-RealBinary $target) { return }
    foreach ($directory in @("$repo/bin", "$repo/models", "$repo/apps/desktop/src-tauri/bin", "$repo/apps/desktop/src-tauri/resources") + ($env:Path -split ';')) {
        if ($directory -and (Test-RealBinary (Join-Path $directory 'libmpv-2.dll'))) { return }
    }
    switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
        'X64' {
            $architecture = 'x86_64'
            $hash = '9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5'
        }
        'Arm64' {
            $architecture = 'aarch64'
            $hash = '2d6c2be4386b90a7f93340df0382272b16769849e1002a055a85dbc7a31786d9'
        }
        default { return }
    }
    $release = '20261210'
    $asset = "mpv-dev-$architecture-$release-git-afd386480c.7z"
    $archive = [IO.Path]::GetTempFileName()
    [IO.Directory]::CreateDirectory($mpvRuntime) | Out-Null
    $stage = "$target.$PID.tmp"
    try {
        Write-Host "Downloading libmpv ($architecture)"
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/$release/$asset" -OutFile $archive -TimeoutSec 90
        if ((Get-ArchiveSha256 $archive) -ne $hash) { throw 'libmpv archive checksum mismatch' }
        # Windows tar uses libarchive, which supports 7-Zip archives.
        $tar = Join-Path $env:SystemRoot 'System32/tar.exe'
        $entries = @(& $tar -tf $archive | Where-Object { $_ -match '^(?:\./)?libmpv-2\.dll$' })
        if ($LASTEXITCODE -ne 0 -or $entries.Count -ne 1) { throw 'Could not locate libmpv-2.dll in the archive' }
        $extract = Start-Process -FilePath $tar -ArgumentList @('-xOf', ('"{0}"' -f $archive), $entries[0]) -RedirectStandardOutput $stage -WindowStyle Hidden -Wait -PassThru
        if ($extract.ExitCode -ne 0 -or (Get-Item -LiteralPath $stage).Length -eq 0) { throw 'Could not extract libmpv-2.dll' }
        if (Test-Path -LiteralPath $target) { [IO.File]::Delete($target) }
        try { [IO.File]::Move($stage, $target) } catch {
            if (!(Test-RealBinary $target)) { throw }
        }
    } finally {
        [IO.File]::Delete($archive)
        [IO.File]::Delete($stage)
    }
}

function Install-RuntimeFile($Package, $Version, $Hash, $Entry) {
    $target = Join-Path $runtime ([IO.Path]::GetFileName($Entry))
    if (Test-Path -LiteralPath $target -PathType Leaf) { return }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Directory]::CreateDirectory($runtime) | Out-Null
    $archive = [IO.Path]::GetTempFileName()
    $stage = "$target.$PID.tmp"
    try {
        $url = "https://api.nuget.org/v3-flatcontainer/$Package/$Version/$Package.$Version.nupkg"
        Write-Host "Downloading $Package $Version"
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive -TimeoutSec 180
        if ((Get-ArchiveSha256 $archive) -ne $Hash) { throw "Checksum mismatch for $Package" }
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry($Entry), $stage)
            [IO.File]::Move($stage, $target)
        } finally { $zip.Dispose() }
    } finally {
        [IO.File]::Delete($archive)
        [IO.File]::Delete($stage)
    }
}

function Find-VulkanSdk {
    $roots = @($env:VULKAN_SDK) + @(Get-ChildItem 'C:\VulkanSDK' -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending | Select-Object -ExpandProperty FullName)
    foreach ($root in $roots) {
        if ($root -and (Test-Path "$root\Bin\glslc.exe") -and
            (Test-Path "$root\Include\vulkan\vulkan.h") -and (Test-Path "$root\Lib\vulkan-1.lib")) {
            & "$root\Bin\glslc.exe" --version | Out-Null
            if ($LASTEXITCODE -eq 0) { return $root }
        }
    }
}

function Install-FfmpegEssentials {
    $ffmpegOut = Join-Path $ffmpegDir 'ffmpeg.exe'
    $ffprobeOut = Join-Path $ffmpegDir 'ffprobe.exe'
    if ((Test-Path -LiteralPath $ffmpegOut -PathType Leaf) -and (Test-Path -LiteralPath $ffprobeOut -PathType Leaf)) { return }
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { return }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Directory]::CreateDirectory($ffmpegDir) | Out-Null
    $archive = [IO.Path]::GetTempFileName()
    try {
        Write-Host 'Downloading Windows x64 essentials FFmpeg + FFprobe'
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -UseBasicParsing -Uri 'https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip' -OutFile $archive -TimeoutSec 300
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            foreach ($name in @('ffmpeg.exe', 'ffprobe.exe')) {
                $entry = $zip.Entries | Where-Object { $_.FullName -like "*/bin/$name" -or $_.FullName -eq "bin/$name" } | Select-Object -First 1
                if (!$entry) { throw "Missing $name inside ffmpeg-release-essentials.zip" }
                $dest = Join-Path $ffmpegDir $name
                $stage = "$dest.$PID.tmp"
                try {
                    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $stage, $true)
                    if (Test-Path -LiteralPath $dest) { [IO.File]::Delete($dest) }
                    [IO.File]::Move($stage, $dest)
                } finally {
                    if (Test-Path -LiteralPath $stage) { [IO.File]::Delete($stage) }
                }
            }
        } finally { $zip.Dispose() }
    } finally {
        if (Test-Path -LiteralPath $archive) { [IO.File]::Delete($archive) }
    }
}

function Stage-RuntimeFile($Source, $Name) {
    if ($Source -and (Test-RealBinary $Source)) {
        [IO.Directory]::CreateDirectory($stagingDir) | Out-Null
        $dest = Join-Path $stagingDir $Name
        $srcItem = Get-Item -LiteralPath $Source
        if (!(Test-Path -LiteralPath $dest) -or ((Get-Item -LiteralPath $dest).Length -ne $srcItem.Length) -or ($srcItem.LastWriteTimeUtc -gt (Get-Item -LiteralPath $dest).LastWriteTimeUtc)) {
            Copy-Item -LiteralPath $Source -Destination $dest -Force
        }
    }
}

function Sync-BundledResources {
    [IO.Directory]::CreateDirectory($stagingDir) | Out-Null
    foreach ($tool in @('ffmpeg.exe', 'ffprobe.exe')) {
        $staged = Join-Path $ffmpegDir $tool
        if (!(Test-Path -LiteralPath $staged -PathType Leaf)) {
            $cmd = Get-Command $tool -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($cmd) { $staged = $cmd.Source }
        }
        Stage-RuntimeFile $staged $tool
    }
    $mpvCandidate = if ($env:ONEPACE_LIBMPV_PATH -and (Test-Path -LiteralPath $env:ONEPACE_LIBMPV_PATH -PathType Leaf)) {
        $env:ONEPACE_LIBMPV_PATH
    } else {
        Join-Path $repoRoot 'models/mpv/libmpv-2.dll'
    }
    Stage-RuntimeFile $mpvCandidate 'libmpv-2.dll'
    foreach ($dll in @('onnxruntime.dll', 'DirectML.dll')) {
        Stage-RuntimeFile (Join-Path $runtime $dll) $dll
    }
    foreach ($cliCandidate in @(
        (Join-Path $repoRoot 'target/release/onepace-cli.exe'),
        (Join-Path $repoRoot 'target/debug/onepace-cli.exe')
    )) {
        if (Test-Path -LiteralPath $cliCandidate -PathType Leaf) {
            Stage-RuntimeFile $cliCandidate 'onepace-cli.exe'
            break
        }
    }
}

$sdk = $null
if ($args[0] -eq '--prepare' -or $args[0] -eq '--bundle') {
    try { Install-Libmpv } catch { Write-Warning "libmpv bootstrap failed. $_" }
    try { Install-FfmpegEssentials } catch { Write-Warning "FFmpeg bootstrap failed. $_" }
}
if ($env:ONEPACE_CPU_ONLY -ne '1' -and $env:PROCESSOR_ARCHITECTURE -eq 'AMD64') {
    try {
        $ProgressPreference = 'SilentlyContinue'
        Install-RuntimeFile microsoft.ai.directml 1.15.4 4E7CB7DDCE8CF837A7A75DC029209B520CA0101470FCDF275C1F49736A3615B9 bin/x64-win/DirectML.dll
        Install-RuntimeFile microsoft.ml.onnxruntime.directml 1.24.2 C9B8ADB96DFB5578097BEA42A7D9B7FF8F300FB3C3A6F3052FE5B702628AB681 runtimes/win-x64/native/onnxruntime.dll
    } catch { Write-Warning "DirectML unavailable. ONNX can use CPU. $_" }
    try {
        $sdk = Find-VulkanSdk
        if (!$sdk -and !$env:CI) {
            winget install --id KhronosGroup.VulkanSDK -e --silent --accept-package-agreements --accept-source-agreements
            $sdk = Find-VulkanSdk
        }
    } catch { Write-Warning "Vulkan installation failed. $_" }
}
Sync-BundledResources
if ($args[0] -eq '--prepare') { exit 0 }
if ($args[0] -eq '--bundle') {
    if ($sdk) {
        $env:VULKAN_SDK = $sdk
        $env:Path = "$sdk\Bin;$env:Path"
        Write-Host "Using Vulkan SDK $sdk"
    }
    Write-Host 'Building release onepace-cli...'
    if ($sdk) {
        cargo build --release -p onepace-cli --features vulkan
        if ($LASTEXITCODE -ne 0) {
            Write-Warning 'Vulkan CLI build failed. Retrying without Vulkan.'
            cargo build --release -p onepace-cli
        }
    } else {
        cargo build --release -p onepace-cli
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Stage-RuntimeFile (Join-Path $repoRoot 'target/release/onepace-cli.exe') 'onepace-cli.exe'
    foreach ($req in @('ffmpeg.exe', 'ffprobe.exe', 'libmpv-2.dll', 'onnxruntime.dll', 'DirectML.dll', 'onepace-cli.exe')) {
        if (!(Test-RealBinary (Join-Path $stagingDir $req))) {
            throw "Missing or invalid staged runtime binary required for bundle: $req in $stagingDir"
        }
    }
    Push-Location (Join-Path $repoRoot 'apps/desktop')
    try {
        npm run tauri -- build
        exit $LASTEXITCODE
    } finally { Pop-Location }
}
if ($args[0] -notin 'run','check','test','build') { $args = @('build','-p','onepace-cli') + $args }
if ($sdk) {
    $env:VULKAN_SDK = $sdk
    $env:Path = "$sdk\Bin;$env:Path"
    Write-Host "Using Vulkan SDK $sdk"
    # Keep nested MSBuild shader projects below MAX_PATH. Leave Tauri's final output in place.
    if (!$env:CARGO_BUILD_BUILD_DIR -and (Test-Path './tauri.conf.json')) {
        $env:CARGO_BUILD_BUILD_DIR = [IO.Path]::GetFullPath("$PSScriptRoot/../target")
    }
    $command = $args[0]
    $rest = @($args | Select-Object -Skip 1)
    cargo $command --features vulkan @rest
    if ($LASTEXITCODE -ne 0 -and $command -eq 'build') {
        Write-Warning 'Vulkan build failed. Retrying without Vulkan.'
        cargo @args
    }
} else {
    Write-Warning 'Vulkan unavailable or disabled. Building with CPU support.'
    cargo @args
}
exit $LASTEXITCODE
