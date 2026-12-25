#!/bin/sh
base=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 1

run_apkdev() {
    for python in python3 /opt/homebrew/bin/python3 /usr/local/bin/python3 /usr/bin/python3; do
        if "$python" -c 'import sys; sys.exit(sys.version_info < (3, 8))' >/dev/null 2>&1; then
            "$python" -B "$base/apkdev.py" "$@"
            return $?
        fi
    done
    echo "需要 Python 3.8 或更新版本。macOS 可使用 brew install python 或 python.org 安装包。" >&2
    return 1
}

run_apkdev "$@"
status=$?
if [ "$#" -eq 0 ] && [ -t 0 ]; then
    printf "按回车退出..."
    read -r answer
fi
exit "$status"
