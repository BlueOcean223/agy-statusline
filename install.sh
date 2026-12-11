#!/bin/bash
# AGY Statusline one-line installer & uninstaller for macOS.
#
# Install / upgrade:
#   curl -fsSL https://raw.githubusercontent.com/BlueOcean223/agy-statusline/main/install.sh | bash
# Uninstall:
#   curl -fsSL https://raw.githubusercontent.com/BlueOcean223/agy-statusline/main/install.sh | bash -s -- uninstall
#
# Optional flags:
#   --version vX.Y.Z   Install a specific release tag
#   --launcher         Create ~/Applications/Antigravity (Statusline).app without prompting
#   --no-launcher      Skip creating the macOS launcher without prompting
#   --purge-data       (uninstall) Also remove plugin_data/agy-statusline without prompting
#
# Environment overrides (useful for mirrors or isolated tests):
#   AGY_STATUSLINE_VERSION   Release tag (e.g. v0.5.5)
#   AGY_STATUSLINE_BASE_URL  Override release download base URL (must serve archive + SHA256SUMS)
#   AGY_STATUSLINE_DIR       Override plugin install directory
#   AGY_STATUSLINE_DATA_DIR  Override plugin data directory
#   AGY_STATUSLINE_LAUNCHER  Override macOS launcher .app path
#   AGY_STATUSLINE_APP       Override Antigravity.app path (used for launcher icon/target)
#   AGY_STATUSLINE_TEST      Set to 1 to skip LaunchServices registration (lsregister)
#
# The entire script is wrapped in main() and invoked on the last line so piped execution
# ("curl ... | bash") never runs a truncated script if the download breaks mid-stream.

main() {
  local repo="BlueOcean223/agy-statusline"
  local action="install"
  local version="${AGY_STATUSLINE_VERSION:-}"
  local launcher_opt=""
  local purge_data="0"

  while [ "$#" -gt 0 ]; do
    case "$1" in
      install|uninstall)
        action="$1"
        shift
        ;;
      --launcher)
        launcher_opt="yes"
        shift
        ;;
      --no-launcher)
        launcher_opt="no"
        shift
        ;;
      --purge-data)
        purge_data="1"
        shift
        ;;
      --version)
        if [ "$#" -lt 2 ] || [ -z "$2" ]; then
          echo "  错误：--version 需要版本号参数（例如 v0.5.5）" >&2
          return 2
        fi
        version="$2"
        shift 2
        ;;
      --version=*)
        version="${1#--version=}"
        shift
        ;;
      -h|--help)
        echo "用法：bash install.sh [install|uninstall] [--version vX.Y.Z] [--launcher|--no-launcher] [--purge-data]"
        return 0
        ;;
      *)
        echo "  未知参数：$1" >&2
        echo "  用法：bash install.sh [install|uninstall] [--version vX.Y.Z] [--launcher|--no-launcher] [--purge-data]" >&2
        return 2
        ;;
    esac
  done

  if [ "$(uname -s)" != "Darwin" ]; then
    echo "  此脚本仅用于 macOS。Windows 请在 PowerShell 中运行 README 中的一行安装命令。" >&2
    return 1
  fi

  local plugin_dir="${AGY_STATUSLINE_DIR:-$HOME/.gemini/config/plugins/agy-statusline}"
  local data_dir="${AGY_STATUSLINE_DATA_DIR:-$HOME/.gemini/antigravity/plugin_data/agy-statusline}"
  local launcher_name="Antigravity (Statusline).app"
  local launcher_path="${AGY_STATUSLINE_LAUNCHER:-$HOME/Applications/$launcher_name}"
  plugin_dir="${plugin_dir%/}"
  data_dir="${data_dir%/}"
  launcher_path="${launcher_path%/}"
  local lsregister="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
  local is_test="${AGY_STATUSLINE_TEST:-0}"

  _is_tty() {
    [ "$is_test" != "1" ] && (exec </dev/tty) 2>/dev/null
  }

  _ask() {
    local prompt="$1" reply=""
    printf '%s' "$prompt" >/dev/tty 2>/dev/null || printf '%s' "$prompt"
    if IFS= read -r reply </dev/tty 2>/dev/null; then
      printf '%s' "$reply"
      return 0
    fi
    return 1
  }

  _find_antigravity_app() {
    if [ -n "${AGY_STATUSLINE_APP:-}" ] && [ -d "$AGY_STATUSLINE_APP" ]; then
      printf '%s' "$AGY_STATUSLINE_APP"
      return 0
    fi
    if [ -d "/Applications/Antigravity.app" ]; then
      printf '%s' "/Applications/Antigravity.app"
      return 0
    fi
    if [ -d "$HOME/Applications/Antigravity.app" ]; then
      printf '%s' "$HOME/Applications/Antigravity.app"
      return 0
    fi
    return 1
  }

  _create_launcher() {
    if [ -L "$launcher_path" ]; then
      echo "  跳过创建启动器：${launcher_path} 是符号链接，拒绝覆盖。" >&2
      return 1
    fi
    local app_path=""
    app_path="$(_find_antigravity_app 2>/dev/null || true)"
    local contents="$launcher_path/Contents"
    local macos_dir="$contents/MacOS"
    local res_dir="$contents/Resources"
    mkdir -p "$macos_dir" "$res_dir" || return 1

    local icon_entry=""
    if [ -n "$app_path" ] && [ -f "$app_path/Contents/Resources/icon.icns" ]; then
      cp -f "$app_path/Contents/Resources/icon.icns" "$res_dir/icon.icns" || return 1
      icon_entry=$'  <key>CFBundleIconFile</key>\n  <string>icon.icns</string>\n'
    else
      rm -f "$res_dir/icon.icns"
    fi

    cat > "$contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Antigravity (Statusline)</string>
  <key>CFBundleDisplayName</key>
  <string>Antigravity (Statusline)</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.blueocean223.agy-statusline.launcher</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>agy-statusline-launcher</string>
${icon_entry}  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

    local bin_path="$macos_dir/agy-statusline-launcher"
    {
      echo '#!/bin/sh'
      echo 'unset ELECTRON_RUN_AS_NODE ELECTRON_NO_ATTACH_CONSOLE NODE_OPTIONS NODE_PATH'
      if [ -n "$app_path" ] && [ "$app_path" != "/Applications/Antigravity.app" ] && [ "$app_path" != "$HOME/Applications/Antigravity.app" ]; then
        local q_app
        q_app="$(printf '%s' "$app_path" | sed "s/'/'\\\\''/g")"
        echo "APP='$q_app'"
        echo '[ -d "$APP" ] || APP="/Applications/Antigravity.app"'
      else
        echo 'APP="/Applications/Antigravity.app"'
      fi
      echo '[ -d "$APP" ] || APP="$HOME/Applications/Antigravity.app"'
      echo '[ -d "$APP" ] || APP="Antigravity"'
      echo 'exec /usr/bin/open -a "$APP" --args --remote-debugging-port=0'
    } > "$bin_path" || return 1
    chmod 755 "$bin_path" || return 1
    /usr/bin/touch "$launcher_path" 2>/dev/null || true
    if [ "$is_test" != "1" ] && [ -x "$lsregister" ]; then
      "$lsregister" -f "$launcher_path" >/dev/null 2>&1 || true
    fi
    return 0
  }

  _remove_launcher() {
    if [ ! -e "$launcher_path" ] && [ ! -L "$launcher_path" ]; then
      return 1
    fi
    if [ -L "$launcher_path" ]; then
      echo "  跳过删除启动器：${launcher_path} 是符号链接。" >&2
      return 1
    fi
    if [ "$is_test" != "1" ] && [ -x "$lsregister" ]; then
      "$lsregister" -u "$launcher_path" >/dev/null 2>&1 || true
    fi
    rm -rf "$launcher_path"
    return 0
  }

  _detect_macos_proxy() {
    if [ -n "${HTTPS_PROXY:-}${https_proxy:-}${ALL_PROXY:-}${all_proxy:-}${HTTP_PROXY:-}${http_proxy:-}" ]; then
      return 0
    fi
    command -v scutil >/dev/null 2>&1 || return 0
    local info https_en https_host https_port http_en http_host http_port
    info="$(scutil --proxy 2>/dev/null || true)"
    https_en="$(printf '%s\n' "$info" | awk -F' *: *' '/^ *HTTPSEnable/{print $2; exit}')"
    https_host="$(printf '%s\n' "$info" | awk -F' *: *' '/^ *HTTPSProxy/{print $2; exit}')"
    https_port="$(printf '%s\n' "$info" | awk -F' *: *' '/^ *HTTPSPort/{print $2; exit}')"
    if [ "$https_en" = "1" ] && [ -n "$https_host" ] && [ -n "$https_port" ]; then
      printf 'http://%s:%s' "$https_host" "$https_port"
      return 0
    fi
    http_en="$(printf '%s\n' "$info" | awk -F' *: *' '/^ *HTTPEnable/{print $2; exit}')"
    http_host="$(printf '%s\n' "$info" | awk -F' *: *' '/^ *HTTPProxy/{print $2; exit}')"
    http_port="$(printf '%s\n' "$info" | awk -F' *: *' '/^ *HTTPPort/{print $2; exit}')"
    if [ "$http_en" = "1" ] && [ -n "$http_host" ] && [ -n "$http_port" ]; then
      printf 'http://%s:%s' "$http_host" "$http_port"
      return 0
    fi
  }

  # ---- Uninstall ----
  if [ "$action" = "uninstall" ]; then
    echo "正在卸载 AGY Statusline…"
    if [ -L "$plugin_dir" ] || [ -e "$plugin_dir/.git" ]; then
      echo "  检测到开发目录或符号链接（${plugin_dir}），已拒绝删除。" >&2
      return 1
    fi
    if [ -d "$plugin_dir" ]; then
      rm -rf "$plugin_dir"
      echo "  ✓ 已移除插件目录：$plugin_dir"
    else
      echo "  • 未找到已安装的插件目录：$plugin_dir"
    fi
    if _remove_launcher; then
      echo "  ✓ 已注销并移除启动器：$launcher_path"
    fi
    if [ -d "$data_dir" ]; then
      local rm_data="0"
      if [ "$purge_data" = "1" ]; then
        rm_data="1"
      elif _is_tty; then
        local ans
        ans="$(_ask "  是否同时删除配置与历史用量数据（${data_dir}）？[y/N] " || true)"
        case "$ans" in
          [yY]|[yY][eE][sS]) rm_data="1" ;;
        esac
      fi
      if [ "$rm_data" = "1" ]; then
        rm -rf "$data_dir"
        echo "  ✓ 已删除数据目录：$data_dir"
      else
        echo "  • 已保留配置与历史用量数据：$data_dir"
      fi
    fi
    echo "卸载完成。Antigravity 会在数秒内自动停用该插件。"
    return 0
  fi

  # ---- Install / Upgrade ----
  if [ -L "$plugin_dir" ] || [ -e "$plugin_dir/.git" ]; then
    echo "  检测到开发目录或符号链接（${plugin_dir}），为防止覆盖源码已取消安装。" >&2
    return 1
  fi

  local curl_proxy_args=()
  local sys_proxy=""
  sys_proxy="$(_detect_macos_proxy)"
  if [ -n "$sys_proxy" ]; then
    curl_proxy_args=(--proxy "$sys_proxy")
  fi

  local tag=""
  if [ -n "$version" ]; then
    case "$version" in
      v*) tag="$version" ;;
      *) tag="v$version" ;;
    esac
  else
    echo "正在获取 AGY Statusline 最新版本…"
    local eff=""
    eff="$(curl -fsSLI --connect-timeout 15 --max-time 30 "${curl_proxy_args[@]}" -o /dev/null -w '%{url_effective}' "https://github.com/${repo}/releases/latest" 2>/dev/null || true)"
    case "$eff" in
      */releases/tag/v*)
        tag="${eff##*/releases/tag/}"
        tag="${tag%%[?#]*}"
        ;;
    esac
    if [ -z "$tag" ]; then
      local api_json=""
      api_json="$(curl -fsSL --connect-timeout 15 --max-time 30 "${curl_proxy_args[@]}" -H 'Accept: application/vnd.github+json' "https://api.github.com/repos/${repo}/releases/latest" 2>/dev/null || true)"
      tag="$(printf '%s' "$api_json" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
    fi
  fi

  if ! printf '%s' "$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$'; then
    echo "  错误：无法获取有效版本号（${tag:-空}）。请检查网络或代理设置，或访问 https://github.com/${repo}/releases/latest 手动下载。" >&2
    return 1
  fi

  local asset="agy-statusline-${tag}-macos-universal.tar.gz"
  local base_url="${AGY_STATUSLINE_BASE_URL:-https://github.com/${repo}/releases/download/${tag}}"
  base_url="${base_url%/}"

  local dl_proxy_args=("${curl_proxy_args[@]}")
  case "$base_url" in
    file://*|http://127.0.0.1*|http://localhost*|http://\[::1\]*)
      dl_proxy_args=()
      ;;
  esac

  local tmp=""
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/agy-statusline-install.XXXXXX")" || {
    echo "  错误：无法创建临时目录。" >&2
    return 1
  }

  local rc=0
  echo "正在下载 AGY Statusline ${tag}（macOS Universal）…"
  if ! curl -fsSL --connect-timeout 15 --max-time 60 "${dl_proxy_args[@]}" "${base_url}/SHA256SUMS" -o "$tmp/SHA256SUMS"; then
    echo "  错误：下载 SHA256SUMS 失败（${base_url}/SHA256SUMS）。" >&2
    rm -rf "$tmp"
    return 1
  fi
  if ! curl -fsSL --connect-timeout 15 --max-time 180 "${dl_proxy_args[@]}" "${base_url}/${asset}" -o "$tmp/${asset}"; then
    echo "  错误：下载安装包失败（${base_url}/${asset}）。" >&2
    rm -rf "$tmp"
    return 1
  fi

  local expected_hash=""
  expected_hash="$(tr -d '\r' < "$tmp/SHA256SUMS" | awk -v f="$asset" '{name=$2; sub(/^\*/, "", name); if (name == f) { print tolower($1); exit }}')"
  if ! printf '%s' "$expected_hash" | grep -Eq '^[0-9a-f]{64}$'; then
    echo "  错误：SHA256SUMS 中未找到 ${asset} 的有效校验和。" >&2
    rm -rf "$tmp"
    return 1
  fi

  local got_hash=""
  got_hash="$(/usr/bin/shasum -a 256 "$tmp/${asset}" | awk '{print tolower($1)}')"
  if [ "$got_hash" != "$expected_hash" ]; then
    echo "  错误：SHA256 校验失败（期望 ${expected_hash}，实际 ${got_hash}）。" >&2
    rm -rf "$tmp"
    return 1
  fi
  echo "  ✓ SHA256 校验通过"

  mkdir -p "$tmp/extract"
  if ! /usr/bin/tar -xzf "$tmp/${asset}" -C "$tmp/extract"; then
    echo "  错误：解压安装包失败。" >&2
    rm -rf "$tmp"
    return 1
  fi
  local extracted="$tmp/extract/agy-statusline"
  if [ ! -f "$extracted/bin/agy-statusline" ] || [ ! -f "$extracted/plugin.json" ]; then
    echo "  错误：安装包结构异常，缺少 bin/agy-statusline 或 plugin.json。" >&2
    rm -rf "$tmp"
    return 1
  fi

  chmod +x "$extracted/bin/agy-statusline"
  /usr/bin/xattr -dr com.apple.quarantine "$extracted" 2>/dev/null || true

  local parent_dir
  parent_dir="$(dirname "$plugin_dir")"
  mkdir -p "$parent_dir" || {
    echo "  错误：无法创建插件根目录 ${parent_dir}。" >&2
    rm -rf "$tmp"
    return 1
  }

  local stage_dir="$parent_dir/.agy-statusline.staging.$$"
  local backup_dir="$parent_dir/.agy-statusline.old.$$"
  rm -rf "$stage_dir" "$backup_dir"
  if ! cp -R "$extracted" "$stage_dir"; then
    echo "  错误：复制插件文件失败。" >&2
    rm -rf "$stage_dir" "$tmp"
    return 1
  fi
  /usr/bin/xattr -dr com.apple.quarantine "$stage_dir" 2>/dev/null || true

  if [ -d "$plugin_dir" ]; then
    if ! mv "$plugin_dir" "$backup_dir"; then
      echo "  错误：无法替换现有插件目录 ${plugin_dir}。" >&2
      rm -rf "$stage_dir" "$tmp"
      return 1
    fi
  fi
  if ! mv "$stage_dir" "$plugin_dir"; then
    if [ -d "$backup_dir" ]; then
      mv "$backup_dir" "$plugin_dir" 2>/dev/null || true
    fi
    echo "  错误：安装新版本失败，已恢复原有插件。" >&2
    rm -rf "$stage_dir" "$tmp"
    return 1
  fi
  rm -rf "$backup_dir" "$tmp"
  echo "  ✓ 已安装 AGY Statusline ${tag} 至：$plugin_dir"

  # Optional macOS launcher (~Applications/Antigravity (Statusline).app)
  local want_launcher="0"
  if [ "$launcher_opt" = "yes" ]; then
    want_launcher="1"
  elif [ "$launcher_opt" = "no" ]; then
    want_launcher="0"
  elif [ -f "$launcher_path/Contents/MacOS/agy-statusline-launcher" ]; then
    want_launcher="1"
  elif _is_tty; then
    echo ""
    echo "  macOS 从程序坞直接打开 Antigravity 时不带 --remote-debugging-port=0 参数，状态栏和中文界面需要重启一次才能生效。"
    local ans
    ans="$(_ask "  是否在 ~/Applications 创建轻量启动器「${launcher_name}」（拖到程序坞即可首次直接生效，不改原版应用）？[Y/n] " || true)"
    case "$ans" in
      [nN]|[nN][oO]) want_launcher="0" ;;
      *) want_launcher="1" ;;
    esac
  fi

  if [ "$want_launcher" = "1" ]; then
    if _create_launcher; then
      echo "  ✓ 已创建/更新启动器：$launcher_path"
      echo "    将其拖到程序坞代替原图标，以后打开即可直接带调试参数生效。"
    fi
  fi

  echo ""
  echo "安装完成！Antigravity 会自动加载插件，可在右上角工具栏或插件菜单打开 Statusline。"
  echo "如需卸载，请运行："
  echo "  curl -fsSL https://raw.githubusercontent.com/${repo}/main/install.sh | bash -s -- uninstall"
  return "$rc"
}

main "$@"
