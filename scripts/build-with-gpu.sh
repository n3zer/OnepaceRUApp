#!/bin/sh
set -eu
ready() {
    glslc --version >/dev/null 2>&1 && {
        [ -f "${VULKAN_SDK:-/usr}/include/vulkan/vulkan.h" ] &&
        { [ -f "${VULKAN_SDK:-/usr}/lib/libvulkan.so" ] || pkg-config --exists vulkan 2>/dev/null; }
    }
}
gpu=false
if [ "$(uname)" = Linux ] && [ "${ONEPACE_CPU_ONLY:-}" != 1 ]; then
    if [ -n "${VULKAN_SDK:-}" ] && [ ! -f "$VULKAN_SDK/include/vulkan/vulkan.h" ]; then
        unset VULKAN_SDK
    fi
    if [ -n "${VULKAN_SDK:-}" ]; then
        export PATH="$VULKAN_SDK/bin:$PATH"
    fi
    if ! ready && command -v apt-get >/dev/null; then
        if [ "$(id -u)" = 0 ]; then
            apt-get install -y libvulkan-dev glslc || :
        else
            sudo -n apt-get install -y libvulkan-dev glslc || :
        fi
    fi
    ready && gpu=true
fi
[ "${1:-}" != --prepare ] || exit 0
case "${1:-}" in
    build|run|check|test) ;;
    *) set -- build -p onepace-cli "$@" ;;
esac
if "$gpu"; then
    subcommand=$1
    shift
    if [ "$subcommand" != build ]; then
        exec cargo "$subcommand" --features vulkan "$@"
    fi
    cargo build --features vulkan "$@" && exit 0
    echo "Vulkan build failed. Retrying without Vulkan." >&2
    exec cargo build "$@"
fi
echo "Vulkan unavailable or disabled. Building with CPU support." >&2
exec cargo "$@"
