#!/bin/sh
# Installs Cluaiz from its GitHub release:
#
#   curl -fsSL https://cluaiz.com/install.sh | bash
#
# It picks the core for this OS and processor, adds the GPU pack for the GPU it finds (NVIDIA: CUDA,
# other GPUs with a Vulkan driver: Vulkan), checks every file against the release's SHA256SUMS.txt
# and unpacks them into one folder. It also installs the Cluaiz App (stage 8): one question at the
# start, "yes" after 15 seconds without an answer or when no one can answer (CI, a script). Nothing
# else outside that folder, the shell's PATH line and the App is changed.
#
# Environment (all optional):
#   CLUAIZ_VERSION      release to install, e.g. 0.1.0 (default: the newest release)
#   CLUAIZ_INSTALL_DIR  where the files go (default: ~/.cluaiz/bin)
#   CLUAIZ_GPU          auto | cuda | vulkan | cpu (default: auto)
#   CLUAIZ_CUDA         12 | 13 (default: the newest pack the NVIDIA driver and GPU can run, see below)
#   CLUAIZ_REINSTALL    1: download every pack again, also those already installed unchanged
#   CLUAIZ_APP          1: install the App without asking; 0: Engine only (default: ask, yes after 15 s)
#   CLUAIZ_APP_VERSION  App release to install, e.g. 0.1.0 (default: the newest App release)
set -eu

REPO="cluaiz/cluaiz"
APP_REPO="cluaiz/cluaiz-app"
INSTALL_DIR="${CLUAIZ_INSTALL_DIR:-$HOME/.cluaiz/bin}"
GPU="${CLUAIZ_GPU:-auto}"

BOLD='\033[1m'; WHITE='\033[1;37m'; CYAN='\033[0;36m'; GRAY='\033[0;90m'; GREEN='\033[0;32m'; RED='\033[0;31m'; NC='\033[0m'
install_step=0
interactive=0
if [ -t 1 ] && [ "${TERM:-dumb}" != dumb ]; then interactive=1; fi
# No color codes in a log file or a CI log
if [ "$interactive" -eq 0 ]; then BOLD=''; WHITE=''; CYAN=''; GRAY=''; GREEN=''; RED=''; NC=''; fi
step() { install_step=$((install_step + 1)); printf "\n  ${CYAN}[%s/8]${NC} %s\n" "$install_step" "$1"; }
done_step() { printf "  ${GREEN}[DONE]${NC} %s\n" "$1"; }
fail() { printf "\n  ${RED}[ERROR] %s${NC}\n" "$1" >&2; exit 1; }

# Bootstrap equivalent of cmd/src/ui/spinner.rs: no installed CLI is available yet.
transfer_view() {
  awk -v got="$1" -v total="$2" -v elapsed="$3" -v complete="$4" -v tick="$5" '
    function bytes(n, u) {
      u=1; while(n>=1024 && u<5){n/=1024;u++}
      return sprintf("%.1f %s",n,units[u])
    }
    BEGIN {
      split("B KiB MiB GiB TiB",units," ")
      split("⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏",frames," ")
      frame=complete ? " " : frames[tick%10+1]
      rate=elapsed>0 ? got/elapsed : 0
      if(complete && total<=0)total=got
      if(total>0){
        percent=int(100*got/total);if(percent>100)percent=100
        filled=int(percent/5);bar=""
        for(i=0;i<20;i++)bar=bar (i<filled ? "#" : "-")
        left=total-got;if(left<0)left=0
        eta=rate>0 ? sprintf("%.0fs",int(left/rate+0.999999)) : "--"
        printf "  %s [%s] %3d%% | %s / %s\n",frame,bar,percent,bytes(got),bytes(total)
        printf "  Left %s | %s/s | File ETA ~%s\n",bytes(left),bytes(rate),eta
      }else{
        printf "  %s [--------------------] --%% | %s / unknown\n",frames[tick%10+1],bytes(got)
        printf "  Left unknown | %s/s | File ETA --\n",bytes(rate)
      }
    }'
}

download_file() {
  dl_url=$1; dl_out=$2; dl_name=$3
  dl_headers="$dl_out.headers"; dl_errors="$dl_out.stderr"
  dl_start=$(date +%s); dl_tick=0; dl_drawn=0; dl_next_log=0
  printf '  %s\n' "$dl_name"
  # --retry: a moment of HTTP 500 / 503 from GitHub (seen right after a release is published) is tried again
  curl -fLsS --retry 3 --retry-delay 2 --connect-timeout 30 --speed-limit 1 --speed-time 120 \
    --dump-header "$dl_headers" --output "$dl_out" --url "$dl_url" 2>"$dl_errors" &
  download_pid=$!
  while kill -0 "$download_pid" 2>/dev/null; do
    draw_download 0
    dl_tick=$((dl_tick + 1))
    sleep 0.25
  done
  dl_code=0
  wait "$download_pid" || dl_code=$?
  download_pid=''
  if [ "$dl_code" -ne 0 ]; then
    cat "$dl_errors" >&2
    fail "download of $dl_name failed (curl $dl_code)"
  fi
  draw_download 1
  rm -f "$dl_headers" "$dl_errors"
}

draw_download() {
  dl_finished=$1
  dl_now=$(date +%s); dl_elapsed=$((dl_now - dl_start))
  if [ "$interactive" -eq 0 ] && [ "$dl_elapsed" -lt "$dl_next_log" ] && [ "$dl_finished" -eq 0 ]; then return; fi
  dl_got=0
  if [ -f "$dl_out" ]; then dl_got=$(wc -c <"$dl_out" | tr -d ' '); fi
  dl_total=0
  if [ -f "$dl_headers" ]; then
    # Reset at every response: a redirect length must not become the final total.
    dl_total=$(awk 'BEGIN{n=0} /^HTTP\//{n=0} tolower($1)=="content-length:"{n=$2;gsub("\r","",n)} END{print n}' "$dl_headers")
  fi
  if [ "$interactive" -eq 1 ] && [ "$dl_drawn" -eq 1 ]; then printf '\033[2A'; fi
  if [ "$interactive" -eq 1 ]; then
    transfer_view "$dl_got" "$dl_total" "$dl_elapsed" "$dl_finished" "$dl_tick" | while IFS= read -r dl_line; do printf '\r\033[2K%s\n' "$dl_line"; done
  else
    transfer_view "$dl_got" "$dl_total" "$dl_elapsed" "$dl_finished" "$dl_tick"
  fi
  dl_drawn=1; dl_next_log=$((dl_elapsed + 5))
}

cleanup() {
  if [ -n "${download_pid:-}" ]; then kill "$download_pid" 2>/dev/null || true; wait "$download_pid" 2>/dev/null || true; fi
  if [ -n "${tmp:-}" ] && [ "${tmp%/*}" = "${scratch_parent:-}" ]; then
    case "$tmp" in "$scratch_parent"/cluaiz-install.*) rm -rf -- "$tmp" ;; esac
  fi
}

# ── Name ──────────────────────────────────────────────────────────────────────────────────────
printf "\n"
printf "\n"
printf "  ${WHITE}         ██████╗██╗     ██╗   ██╗ █████╗ ██╗███████╗${NC}\n"
printf "  ${WHITE}        ██╔════╝██║     ██║   ██║██╔══██╗██║╚══███╔╝${NC}\n"
printf "  ${WHITE}        ██║     ██║     ██║   ██║███████║██║  ███╔╝ ${NC}\n"
printf "  ${WHITE}        ██║     ██║     ██║   ██║██╔══██║██║ ███╔╝  ${NC}\n"
printf "  ${WHITE}        ╚██████╗███████╗╚██████╔╝██║  ██║██║███████╗${NC}\n"
printf "  ${WHITE}         ╚═════╝╚══════╝ ╚═════╝ ╚═╝  ╚═╝╚═╝╚══════╝${NC}\n"
printf "\n  ${GRAY}Installing cluaiz...${NC}\n\n"

need() { command -v "$1" >/dev/null 2>&1 || fail "'$1' is needed; install it and run this again"; }

# ── The App question, asked once before anything is downloaded ────────────────────────────────
# `curl ... | bash` gives the script on stdin, so the answer is read from the terminal (/dev/tty).
# Yes unless the person answers n: no answer in 15 seconds, or no terminal (CI, a script), means
# yes. CLUAIZ_APP=1 / 0 decides without the question.
install_app=1
case "${CLUAIZ_APP:-}" in
  0 | no | n | false | NO | N | FALSE) install_app=0 ;;
  '')
    if (exec </dev/tty) 2>/dev/null; then
      printf "  Install the Cluaiz App too? [Y/n] (yes in 15 s; CLUAIZ_APP=0 installs the Engine only) "
      answer=''
      if command -v bash >/dev/null 2>&1; then
        answer=$(bash -c 'read -r -t 15 a </dev/tty && printf %s "$a"' 2>/dev/null || true)
      else
        read -r answer </dev/tty || true
      fi
      case "$answer" in
        n* | N*) install_app=0; printf 'no\n' ;;
        '') printf 'yes (no answer)\n' ;;
        *) printf 'yes\n' ;;
      esac
    fi
    ;;
esac
step 'Checking this system'
need curl
need tar
if command -v sha256sum >/dev/null 2>&1; then SHA="sha256sum"
elif command -v shasum >/dev/null 2>&1; then SHA="shasum -a 256"
else fail "'sha256sum' or 'shasum' is needed to check the download"; fi

# ── Platform ──────────────────────────────────────────────────────────────────────────────────
case "$(uname -s)" in
  Linux) os="linux" ;;
  Darwin) os="mac" ;;
  *) fail "this installer is for Linux and macOS; on Windows use install.ps1" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch="x64" ;;
  aarch64 | arm64) arch="arm64" ;;
  *) fail "processor $(uname -m) is not supported yet" ;;
esac
if [ "$os" = "mac" ]; then
  # A terminal under Rosetta reports x86_64 on an Apple Silicon Mac
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = "1" ] && arch="arm64"
  [ "$arch" = "arm64" ] || fail "Cluaiz needs a Mac with Apple Silicon (M1 or newer); Intel Macs are not supported yet"
  # The macOS core is built for macOS 14: on an older version it does not start
  macos=$(sw_vers -productVersion 2>/dev/null || true)
  if [ -n "$macos" ] && [ "${macos%%.*}" -lt 14 ] 2>/dev/null; then
    fail "macOS $macos found; Cluaiz needs macOS 14 (Sonoma) or newer"
  fi
fi
platform="$os-$arch"

if [ "$os" = "linux" ]; then
  # The release is built on Ubuntu 24.04: the cluaiz binary needs glibc 2.39 or newer
  glibc=$(ldd --version 2>/dev/null | head -n1 | grep -oE '[0-9]+\.[0-9]+$' || true)
  if [ -n "$glibc" ]; then
    major=${glibc%.*}; minor=${glibc#*.}
    if [ "$major" -lt 2 ] || { [ "$major" -eq 2 ] && [ "$minor" -lt 39 ]; }; then
      fail "glibc $glibc found; Cluaiz needs glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 or newer)"
    fi
  fi
fi

# ── GPU ───────────────────────────────────────────────────────────────────────────────────────
exists() { for path in "$@"; do [ -e "$path" ] && return 0; done; return 1; }
# An AMD GPU with more than 2 GiB of its own memory. An APU (Ryzen with Radeon graphics) has only
# a small part of the RAM set aside, and on such an integrated GPU the CPU is often as fast
amd_discrete() {
  for dev in /sys/class/drm/card*/device; do
    [ "$(cat "$dev/vendor" 2>/dev/null)" = "0x1002" ] || continue
    vram=$(cat "$dev/mem_info_vram_total" 2>/dev/null || echo 0)
    [ "$vram" -gt 2147483648 ] 2>/dev/null && return 0
  done
  return 1
}
if [ "$GPU" = "auto" ]; then
  GPU="cpu"
  if [ "$os" = "linux" ]; then
    if command -v nvidia-smi >/dev/null 2>&1 && nvidia-smi -L >/dev/null 2>&1; then
      GPU="cuda"
    elif exists /usr/lib*/libvulkan.so.1 /usr/lib*/*/libvulkan.so.1 && amd_discrete; then
      # A discrete AMD GPU with a Vulkan loader. Integrated GPUs are often slower than the CPU, so
      # they and Intel GPUs stay on the CPU unless CLUAIZ_GPU=vulkan is set
      GPU="vulkan"
    elif grep -qs 0x1002 /sys/class/drm/card*/device/vendor; then
      printf "  ${GRAY}- Integrated AMD GPU found; models run on the CPU. To try the GPU: CLUAIZ_GPU=vulkan${NC}\n"
    fi
  fi
fi
[ "$os" = "mac" ] && GPU="cpu" # Metal is inside the macOS core
done_step "Platform $platform, requested GPU: $GPU"
scratch_parent=$(cd "${TMPDIR:-/tmp}" && pwd -P)
tmp=$(mktemp -d "$scratch_parent/cluaiz-install.XXXXXXXX")
download_pid=''
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# ── Release ───────────────────────────────────────────────────────────────────────────────────
step "Finding the release"
if [ -n "${CLUAIZ_VERSION:-}" ]; then
  tag="v${CLUAIZ_VERSION#v}"
else
  # The newest release, pre-releases included
  # sed reads the whole answer (grep -m1 stopped early and curl printed "Failure writing output")
  # The GitHub API allows 60 calls an hour per IP, which offices, CI runners and mobile networks
  # share; when it refuses, the releases feed on github.com (no such limit) gives the newest tag
  tag=''
  if curl -fsS --retry 2 --connect-timeout 30 --output "$tmp/release.json" \
      --url "https://api.github.com/repos/$REPO/releases?per_page=1" 2>"$tmp/release.err"; then
    tag=$(sed -n -E 's/.*"tag_name": *"([^"]+)".*/\1/p' "$tmp/release.json" | head -n 1)
  else
    printf "  ${GRAY}- GitHub API not available (%s); reading the releases feed${NC}\n" "$(head -n 1 "$tmp/release.err")"
  fi
  if [ -z "$tag" ]; then
    download_file "https://github.com/$REPO/releases.atom" "$tmp/releases.atom" 'Release list'
    tag=$(sed -n -E 's#.*/releases/tag/([^"<]+).*#\1#p' "$tmp/releases.atom" | head -n 1)
  fi
  [ -n "$tag" ] || fail "no release found on github.com/$REPO (set CLUAIZ_VERSION to choose one)"
fi
version=${tag#v}
base="https://github.com/$REPO/releases/download/$tag"
if [ "$os" = "mac" ]; then gpu_text="Metal, inside the core"; else gpu_text="$GPU"; fi
done_step "Release $tag ($platform, GPU: $gpu_text)"

step 'Reading the package manifest'
download_file "$base/SHA256SUMS.txt" "$tmp/SHA256SUMS.txt" 'SHA256SUMS.txt'

files="cluaiz-$version-$platform.tar.gz"
case "$GPU" in
  cuda)
    cuda="${CLUAIZ_CUDA:-}"
    if [ -z "$cuda" ]; then
      # A pack runs on a GPU it has ready-made code for, given a driver of the same CUDA major version.
      # For other GPUs (e.g. Turing, RTX 20) the driver compiles the pack's code on first use, and only a
      # driver at least as new as the pack's toolkit can: nvidia-smi prints the newest CUDA version the
      # driver supports. Toolkits and ready-made GPUs of cluaize-llama-driver.yml (linux-cuda, llama.cpp's
      # default architectures): CUDA 13.4 for 8.6 8.9 12.0 12.1, needs 7.5+; CUDA 12.8 for 8.6 8.9 12.0
      drv=$(nvidia-smi 2>/dev/null | grep -oE 'CUDA (UMD )?Version: *[0-9]+\.[0-9]+' | head -n1 | grep -oE '[0-9]+\.[0-9]+$')
      drv_num=0
      [ -n "$drv" ] && drv_num=$(( ${drv%.*} * 100 + ${drv#*.} ))
      caps=$(nvidia-smi --query-gpu=compute_cap --format=csv,noheader 2>/dev/null | tr -d '.\r')
      # runs <major> <toolkit as 1304> <lowest GPU> <ready-made GPUs>: true when every GPU can run it
      runs() {
        [ "$drv_num" -ge $(( $1 * 100 )) ] && [ -n "$caps" ] || return 1
        for c in $caps; do
          [ "$c" -ge "$3" ] 2>/dev/null || return 1
          [ "$drv_num" -ge "$2" ] && continue
          case " $4 " in *" $c "*) ;; *) return 1 ;; esac
        done
      }
      if runs 13 1304 75 "86 89 120 121"; then cuda=13
      elif runs 12 1208 50 "86 89 120"; then cuda=12
      else
        printf "  ${GRAY}- The NVIDIA driver (CUDA %s) is too old for the CUDA packs; update it for CUDA. Using Vulkan meanwhile${NC}\n" "${drv:-unknown}"
        GPU="vulkan"
      fi
    fi
    if [ "$GPU" = cuda ]; then
      files="$files cluaiz-$version-$platform-llama-cuda$cuda.tar.gz cluaiz-$version-$platform-cudart$cuda.tar.gz cluaiz-$version-$platform-onnx-cuda$cuda.tar.gz"
      GPU="cuda$cuda"
    fi
    ;;
esac
[ "$GPU" = vulkan ] && files="$files cluaiz-$version-$platform-llama-vulkan.tar.gz"

# ── Installed packs ───────────────────────────────────────────────────────────────────────────
# Each pack installed here has a record, $INSTALL_DIR/packs/<pack>.txt: its name (core, llama-cuda13,
# cudart13, onnx-cuda13, ...), its SHA-256, the release it came from and the files it put in place.
# An update keeps a pack whose SHA-256 is the same as the release's and whose files are all still
# there; a release that reuses its drivers ships them byte for byte, so only the core is downloaded.
# CLUAIZ_REINSTALL=1 downloads every pack again.
packs_dir="$INSTALL_DIR/packs"
pack_name() {
  pn=${1#"cluaiz-$version-$platform"}; pn=${pn%.tar.gz}; pn=${pn#-}
  [ -n "$pn" ] || pn=core
  printf '%s' "$pn"
}
record_field() { sed -n "s/^$2: //p" "$1" | head -n 1; }
record_files() { sed '1,/^files:$/d' "$1"; }
# True when the pack recorded here has this SHA-256 and every file it put in place is still there
pack_unchanged() {
  [ "${CLUAIZ_REINSTALL:-0}" = 1 ] && return 1
  rec="$packs_dir/$(pack_name "$1").txt"
  [ -f "$rec" ] && [ "$(record_field "$rec" sha256)" = "$2" ] || return 1
  [ -n "$(record_files "$rec")" ] || return 1
  record_files "$rec" | while IFS= read -r f; do
    [ -z "$f" ] || [ -e "$INSTALL_DIR/$f" ] || exit 1
  done
}
# write_record <archive> <sha256> <files list file>: `since` stays the release that first brought
# this exact pack
write_record() {
  rec="$packs_dir/$(pack_name "$1").txt"
  since=$version
  if [ -f "$rec" ] && [ "$(record_field "$rec" sha256)" = "$2" ]; then
    since=$(record_field "$rec" since); [ -n "$since" ] || since=$version
  fi
  mkdir -p "$packs_dir"
  {
    printf 'pack: %s\nsha256: %s\narchive: %s\nrelease: %s\nsince: %s\nfiles:\n' \
      "$(pack_name "$1")" "$2" "$1" "$version" "$since"
    cat "$3"
  } >"$rec.tmp" && mv "$rec.tmp" "$rec"
}

# ── Download, check, unpack ───────────────────────────────────────────────────────────────────
available=''; package_count=0; kept=''
for file in $files; do
  if ! grep -q " \*\{0,1\}$file\$" "$tmp/SHA256SUMS.txt"; then
    case "$file" in
      "cluaiz-$version-$platform.tar.gz") fail "release $tag has no build for $platform" ;;
      *) printf "  ${GRAY}- %s is not in this release; models run on the CPU instead${NC}\n" "$file"; continue ;;
    esac
  fi
  expected=$(grep " \*\{0,1\}$file\$" "$tmp/SHA256SUMS.txt" | cut -d' ' -f1)
  if pack_unchanged "$file" "$expected"; then
    since=$(record_field "$packs_dir/$(pack_name "$file").txt" since)
    printf "  ${GRAY}- %s: same as installed (since %s), kept${NC}\n" "$(pack_name "$file")" "${since:-?}"
    kept="$kept $file"
    continue
  fi
  available="$available $file"; package_count=$((package_count + 1))
done
step "Downloading packages (0/$package_count verified)"
verified=0
for file in $available; do
  printf '  Package %s/%s: %s\n' "$((verified + 1))" "$package_count" "$file"
  download_file "$base/$file" "$tmp/$file" "$file"
  printf '  Checking SHA-256: %s\n' "$file"
  expected=$(grep " \*\{0,1\}$file\$" "$tmp/SHA256SUMS.txt" | cut -d' ' -f1)
  actual=$(cd "$tmp" && $SHA "$file" | cut -d' ' -f1)
  [ "$expected" = "$actual" ] || fail "$file does not match SHA256SUMS.txt (expected $expected, got $actual)"
  verified=$((verified + 1))
  done_step "$file (checksum OK; $verified/$package_count verified)"
done

step "Installing into $INSTALL_DIR"
mkdir -p "$INSTALL_DIR"
unpacked=0
for file in $available; do
  printf '  Extracting %s/%s: %s\n' "$((unpacked + 1))" "$package_count" "$file"
  tar -xzf "$tmp/$file" -C "$INSTALL_DIR"
  tar -tzf "$tmp/$file" | sed -e 's#^\./##' -e '/^$/d' >"$tmp/$file.files"
  write_record "$file" "$(grep " \*\{0,1\}$file\$" "$tmp/SHA256SUMS.txt" | cut -d' ' -f1)" "$tmp/$file.files"
  unpacked=$((unpacked + 1))
done
# A kept pack's record names this release, so the next update compares against it
for file in $kept; do
  rec="$packs_dir/$(pack_name "$file").txt"
  sed -e "s/^archive: .*/archive: $file/" -e "s/^release: .*/release: $version/" "$rec" >"$rec.tmp" && mv "$rec.tmp" "$rec"
done
chmod +x "$INSTALL_DIR/cluaiz"
done_step "Installed into $INSTALL_DIR"

# ── PATH ──────────────────────────────────────────────────────────────────────────────────────
step 'Preparing runtime and PATH'
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    line="export PATH=\"$INSTALL_DIR:\$PATH\""
    # The login shell's own file is written even when it does not exist yet: a new macOS account
    # uses zsh and often has no ~/.zshrc
    login_shell=$(basename "${SHELL:-sh}")
    shell_rc=''
    [ "$login_shell" = "zsh" ] && shell_rc="${ZDOTDIR:-$HOME}/.zshrc"
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
      if [ -f "$rc" ] && ! grep -qF "$INSTALL_DIR" "$rc"; then
        printf '\n# Cluaiz\n%s\n' "$line" >>"$rc"
      fi
    done
    if [ -n "$shell_rc" ] && ! grep -qsF "$INSTALL_DIR" "$shell_rc"; then
      printf '\n# Cluaiz\n%s\n' "$line" >>"$shell_rc"
    fi
    if [ "$login_shell" = "fish" ]; then
      mkdir -p "$HOME/.config/fish/conf.d"
      printf 'fish_add_path %s\n' "$INSTALL_DIR" >"$HOME/.config/fish/conf.d/cluaiz.fish"
    fi
    printf "  ${GRAY}Open a new terminal (or run: %s) to use 'cluaiz'${NC}\n" "$line"
    ;;
esac

done_step 'Runtime and PATH ready'

step 'Verifying the installed Engine'
"$INSTALL_DIR/cluaiz" --version
# ── The App ───────────────────────────────────────────────────────────────────────────────────
# Its own release (github.com/cluaiz/cluaiz-app, tags app-v<version>) with its own SHA256SUMS.txt.
# Linux x64: the AppImage as $INSTALL_DIR/cluaiz-app (one file, no root needed). macOS: the app from
# the DMG into /Applications (~/Applications when that is not writable). The record
# $INSTALL_DIR/packs/app.txt keeps the file's SHA-256: an update installs the App again when that
# hash changed, also when the version number stayed the same (a rebuilt release). A failed App
# install leaves the Engine installed and says how to get the App.
step 'Installing the App'
app_warn() {
  printf "  [WARN] The App was not installed: %s\n" "$1"
  printf "  ${GRAY}- The Engine is installed. Get the App from https://github.com/%s/releases${NC}\n" "$APP_REPO"
}
install_the_app() {
  if [ -n "${CLUAIZ_APP_VERSION:-}" ]; then
    app_tag="app-v$(printf %s "$CLUAIZ_APP_VERSION" | sed -E 's/^(app-)?v//')"
  else
    app_tag=''
    if curl -fsS --retry 2 --connect-timeout 30 --output "$tmp/app-release.json" \
        --url "https://api.github.com/repos/$APP_REPO/releases?per_page=1" 2>/dev/null; then
      app_tag=$(sed -n -E 's/.*"tag_name": *"([^"]+)".*/\1/p' "$tmp/app-release.json" | head -n 1)
    fi
    if [ -z "$app_tag" ]; then
      (download_file "https://github.com/$APP_REPO/releases.atom" "$tmp/app-releases.atom" 'App release list') || return 1
      app_tag=$(sed -n -E 's#.*/releases/tag/([^"<]+).*#\1#p' "$tmp/app-releases.atom" | head -n 1)
    fi
    [ -n "$app_tag" ] || { app_warn "no App release found on github.com/$APP_REPO"; return 0; }
  fi
  app_base="https://github.com/$APP_REPO/releases/download/$app_tag"
  (download_file "$app_base/SHA256SUMS.txt" "$tmp/app-SHA256SUMS.txt" 'App SHA256SUMS.txt') || return 1
  case "$os-$arch" in
    linux-x64) app_pattern='_amd64\.AppImage$' ;;
    mac-*) app_pattern='_universal\.dmg$' ;;
    *) app_warn "no App build for $os $arch yet"; return 0 ;;
  esac
  app_line=$(grep -E "$app_pattern" "$tmp/app-SHA256SUMS.txt" | head -n 1)
  [ -n "$app_line" ] || { app_warn "App release $app_tag has no build for $os $arch"; return 0; }
  app_sum=$(printf %s "$app_line" | cut -d' ' -f1)
  app_file=$(printf %s "$app_line" | sed -E 's/^[0-9a-f]+ +\*?//')
  if [ "$os" = "mac" ]; then
    app_dir=/Applications
    [ -w "$app_dir" ] || { app_dir="$HOME/Applications"; mkdir -p "$app_dir"; }
    app_path="$app_dir/Cluaiz App.app"
    # The bundle keeps the name it had in the DMG; an earlier install recorded where it went
    [ -f "$packs_dir/app.txt" ] && [ -n "$(record_field "$packs_dir/app.txt" path)" ] && app_path=$(record_field "$packs_dir/app.txt" path)
  else
    app_path="$INSTALL_DIR/cluaiz-app"
  fi
  app_rec="$packs_dir/app.txt"
  if [ "${CLUAIZ_REINSTALL:-0}" != 1 ] && [ -f "$app_rec" ] && [ "$(record_field "$app_rec" sha256)" = "$app_sum" ] && [ -e "$app_path" ]; then
    done_step "App $app_tag: same as installed, kept"
    return 0
  fi
  (download_file "$app_base/$app_file" "$tmp/$app_file" "$app_file") || return 1
  actual=$(cd "$tmp" && $SHA "$app_file" | cut -d' ' -f1)
  [ "$actual" = "$app_sum" ] || { app_warn "$app_file does not match the App's SHA256SUMS.txt"; return 0; }
  if [ "$os" = "mac" ]; then
    mnt="$tmp/app-dmg"; mkdir -p "$mnt"
    hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$tmp/$app_file" >/dev/null || { app_warn 'the DMG did not open'; return 0; }
    app_src=$(ls -d "$mnt"/*.app 2>/dev/null | head -n 1)
    [ -n "$app_src" ] || { hdiutil detach "$mnt" >/dev/null 2>&1; app_warn 'the DMG has no app inside'; return 0; }
    app_path="$app_dir/$(basename "$app_src")"
    rm -rf "$app_path"
    cp -R "$app_src" "$app_dir/" || { hdiutil detach "$mnt" >/dev/null 2>&1; app_warn "copy into $app_dir failed"; return 0; }
    hdiutil detach "$mnt" >/dev/null 2>&1 || true
    # The DMG is not notarized yet: without this, macOS refuses to open the downloaded app
    xattr -dr com.apple.quarantine "$app_path" 2>/dev/null || true
  else
    cp "$tmp/$app_file" "$app_path.tmp" && chmod +x "$app_path.tmp" && mv "$app_path.tmp" "$app_path"
  fi
  mkdir -p "$packs_dir"
  printf 'pack: app\nsha256: %s\narchive: %s\nrelease: %s\npath: %s\n' "$app_sum" "$app_file" "$app_tag" "$app_path" >"$app_rec"
  done_step "App $app_tag installed (checksum OK): $app_path"
}
if [ "$install_app" -eq 0 ]; then
  printf "  ${GRAY}- Skipped (Engine only). Get the App later: https://github.com/%s/releases${NC}\n" "$APP_REPO"
else
  install_the_app || app_warn 'a download failed'
fi

printf "\n  ${GREEN}[DONE] Cluaiz is installed (8/8 stages complete).${NC}\n"
printf "  ${GRAY}Next: cluaiz pull <model>   then   cluaiz run <model>${NC}\n\n"
