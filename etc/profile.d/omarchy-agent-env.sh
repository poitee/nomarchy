# shellcheck shell=bash
# Silent agent & toolchain PATH augmentation for login shells
for _om_d in "/data/cache/cargo/bin" "$HOME/.local/bin" "$HOME/.local/share/mise/shims"; do
  if [[ -d $_om_d ]] && [[ ":${PATH}:" != *":${_om_d}:"* ]]; then
    PATH="${_om_d}:${PATH}"
  fi
done
if [[ -d /opt/rocm/bin ]] && [[ ":${PATH}:" != *":/opt/rocm/bin:"* ]]; then
  PATH="${PATH}:/opt/rocm/bin"
fi
export PATH
unset _om_d
