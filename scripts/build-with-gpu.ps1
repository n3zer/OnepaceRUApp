$ErrorActionPreference = 'Stop'
$runtime = Join-Path $PSScriptRoot '../models/onnxruntime-1.24.2-x86_64'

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

function Install-Libmpv {
    if ($env:ONEPACE_LIBMPV_PATH -and (Test-Path -LiteralPath $env:ONEPACE_LIBMPV_PATH)) { return }
    $repo = Split-Path -Parent $PSScriptRoot
    $mpvRuntime = Join-Path $repo 'models/mpv'
    $target = Join-Path $mpvRuntime 'libmpv-2.dll'
    if (Test-Path -LiteralPath $target -PathType Leaf) { return }
    foreach ($directory in @("$repo/bin", "$repo/models", "$repo/apps/desktop/src-tauri/bin", "$repo/apps/desktop/src-tauri/resources") + ($env:Path -split ';')) {
        if ($directory -and (Test-Path -LiteralPath (Join-Path $directory 'libmpv-2.dll') -PathType Leaf)) { return }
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
        try { [IO.File]::Move($stage, $target) } catch {
            if (!(Test-Path -LiteralPath $target -PathType Leaf)) { throw }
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

$sdk = $null
if ($args[0] -eq '--prepare') {
    try { Install-Libmpv } catch { Write-Warning "libmpv bootstrap failed. $_" }
}
if ($env:ONEPACE_CPU_ONLY -ne '1' -and $env:PROCESSOR_ARCHITECTURE -eq 'AMD64') {
    try {
        $ProgressPreference = 'SilentlyContinue'
        Install-RuntimeFile microsoft.ai.directml 1.15.4 4E7CB7DDCE8CF837A7A75DC029209B520CA0101470FCDF275C1F49736A3615B9 bin/x64-win/DirectML.dll
        Install-RuntimeFile microsoft.ml.onnxruntime.directml 1.24.2 C9B8ADB96DFB5578097BEA42A7D9B7FF8F300FB3C3A6F3052FE5B702628AB681 runtimes/win-x64/native/onnxruntime.dll
    } catch { Write-Warning "DirectML unavailable. ONNX can use CPU. $_" }
    try {
        $sdk = Find-VulkanSdk
        if (!$sdk) {
            winget install --id KhronosGroup.VulkanSDK -e --silent --accept-package-agreements --accept-source-agreements
            $sdk = Find-VulkanSdk
        }
    } catch { Write-Warning "Vulkan installation failed. $_" }
}
if ($args[0] -eq '--prepare') { exit 0 }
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
