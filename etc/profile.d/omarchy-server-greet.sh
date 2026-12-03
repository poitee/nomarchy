# shellcheck shell=bash
# /etc/profile.d/omarchy-server-greet.sh

if [[ $- == *i* && -t 0 && -t 1 && -z ${TMUX:-} && -z ${HC_SESSION:-} ]]; then
  _om_tty=$(tty 2>/dev/null || true)
  if [[ ${OMARCHY_SSH_SHELL:-0} == 1 || $_om_tty == /dev/tty[0-9]* || $_om_tty == /dev/ttyS* ]]; then
    if command -v omarchy-server-status >/dev/null 2>&1; then
      omarchy-server-status --banner || true
    fi
    if command -v nomarchy >/dev/null 2>&1; then
      printf 'Run \033[1;36mnomarchy\033[0m for the server management TUI (or \033[1;36mnomarchy --perf\033[0m for live graphs).\n'
    fi
  fi
  unset _om_tty
fi
