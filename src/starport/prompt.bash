# Keep the compiled layouts local to this editor, out of child environments.
_starport_presets=${STARPORT_PRESETS-}
unset STARPORT_PRESETS
# Interactive Bash only. Keep the user's interactive settings and history policy.
if [[ -r ~/.bashrc ]]; then
    source ~/.bashrc
elif [[ -r /etc/bashrc ]]; then
    source /etc/bashrc
fi
if [[ ! ${BLE_VERSION-} ]]; then
    source "$STARPORT_BLESH/ble.sh" --noattach || return
fi

PROMPT_DIRTRIM=${PROMPT_DIRTRIM:-3}
ble-import contrib/prompt-git
ble-import contrib/prompt-elapsed
bleopt complete_auto_complete=1 complete_auto_delay=120
# Keep transient shell notices off the scrollback and clear them with the prompt.
bleopt vbell_align=panel
# The first line of a multiline prompt stays on its own row as the grid grows.
bleopt canvas_winch_action=redraw-prev
# Failed directory changes remain in history. Never use them as path candidates.
function _starport_directory_command {
    [[ ${_ble_edit_str:0:_ble_edit_ind} =~ ^[[:space:]]*(cd|pushd)[[:space:]] ]]
}
function ble/complete/auto-complete/source:starport-history {
    _starport_directory_command && return 1
    ble/complete/auto-complete/source:history "$@"
}
ble-import lib/core-complete
_ble_complete_auto_source=("${_ble_complete_auto_source[@]/#history/starport-history}")

# Avoid Bash's regular file fallback when no directory matches.
function ble/complete/context:starport-dir/generate-sources {
    ble/complete/context:syntax/generate-sources || return "$?"
    ble/complete/context/overwrite-sources starport-dir
}

# Favor the shortest extension of the typed prefix. Keep ble.sh's ordering
# for ties and move the display, insertion and action data together.
function ble/complete/source:starport-dir {
    local first=$cand_count best=$cand_count i field
    ble/complete/source:dir "$@" || return "$?"
    for ((i=first+1; i<cand_count; i++)); do
        if (( ${#cand_cand[i]} < ${#cand_cand[best]} )); then
            best=$i
        fi
    done
    if ((best != first)); then
        for field in cand_cand cand_word cand_pack; do
            local -n entries=$field
            entries=("${entries[@]:0:first}" "${entries[best]}" "${entries[@]:first:best-first}" "${entries[@]:best+1}")
        done
    fi
}

function ble/widget/starport-history-tab {
    if _starport_directory_command; then
        ble/widget/starport-tab
    else
        ble/widget/complete context=dynamic-history
    fi
}

# Restrict Tab to prefixes. Keep fuzzy matching available in history search.
function ble/widget/starport-tab {
    local bleopt_complete_ambiguous= status
    # A second Tab after a unique completion must not start the next argument.
    if [[ $LASTWIDGET == "$WIDGET" && $_ble_complete_state == complete &&
          ${_ble_edit_str:0:_ble_edit_ind} == *' ' ]]; then
        return 0
    fi
    # Complete the shared prefix first. ble.sh enters the menu on repetition.
    if _starport_directory_command && [[ ! $CDPATH &&
        ! ${_ble_edit_str:0:_ble_edit_ind} =~ [[:space:]]-[^[:space:]]*$ ]]; then
        ble/widget/complete no-bell:context=starport-dir
        return
    fi
    ble/widget/complete no-bell && return 0
    status=$?
    if ((status == 1)) && [[ $LASTWIDGET == "$WIDGET" && $_ble_edit_str ]] &&
        ble/complete/auto-complete/source:starport-history; then
        ble/widget/auto_complete/insert
        return
    fi
    return "$status"
}
bind "set completion-ignore-case on"
# Reserve the same padding on every item so cycling never shifts the grid.
if ! declare -F _starport_render_candidate >/dev/null &&
    ble/function#copy ble/complete/menu-complete.class/render-item _starport_render_candidate; then
    function ble/complete/menu-complete.class/render-item {
        local indicator='   ' status=0
        [[ :$2: == *:selected:* ]] && indicator=' ❯ '
        ble/canvas/trace-text "$indicator" nonewline || return 1
        local marker=$ret
        _starport_render_candidate "$@" || status=$?
        local label=$ret
        ble/canvas/trace-text ' ' nonewline || status=1
        if [[ :$2: == *:selected:* ]]; then
            ret=$_starport_focus$marker$_ble_term_sgr0$label$_starport_focus$ret$_ble_term_sgr0
        else
            ret=$marker$label$ret
        fi
        return "$status"
    }
fi
bleopt complete_menu_complete_opts=insert-selection
for _starport_map in emacs vi_imap; do
    ble-bind -m "$_starport_map" -f C-i starport-tab
    ble-bind -m "$_starport_map" -f TAB starport-tab
    ble-bind -m "$_starport_map" -f M-TAB starport-history-tab
    ble-bind -m "$_starport_map" -f M-C-i starport-history-tab
    ble-bind -m "$_starport_map" -f S-TAB "menu-complete backward"
done
unset _starport_map
ble-bind -m menu_complete -f M-TAB "menu/forward cyclic"
ble-bind -m menu_complete -f M-C-i "menu/forward cyclic"
if [[ -o history ]] && [[ -n ${HISTFILE-} && ${HISTFILE} != /dev/null ]]; then
    shopt -s histappend
    bleopt history_share=1
fi

# Bind only the history widget. Keep document editing and directory keys intact.
if [[ -x $STARPORT_FZF/bin/fzf ]]; then
    [[ :$PATH: == *":$STARPORT_FZF/bin:"* ]] || PATH="$STARPORT_FZF/bin:$PATH"
    ble/function#push bind :
    source "$STARPORT_FZF/share/fzf/key-bindings.bash"
    ble/function#pop bind
    ble-bind -m emacs -x C-r __fzf_history__
    ble-bind -m vi_imap -x C-r __fzf_history__
fi

function ble/prompt/backslash:starport/parent {
    ble/prompt/unit/add-hash '$PWD'
    ble/prompt/.update-working-directory
    if [[ $prompt_cache_wd == */* && $prompt_cache_wd != / ]]; then
        local ret
        ble/prompt/.escape-control-characters "${prompt_cache_wd%/*}/"
        ble/prompt/print "$ret"
    fi
}

function ble/prompt/backslash:starport/prism {
    ble/prompt/unit/add-hash '$PWD'
    ble/prompt/.update-working-directory
    local path=$prompt_cache_wd ret index=0
    local -a hues=('#FFBC60' '#59F7DE' '#89ACFF' '#B7FB76')
    while [[ $path == */* ]]; do
        ble/color/spec2g "fg=${hues[index % 4]}"
        ble/color/g2sgr-ansi "$ret"
        ble/prompt/print "$ret"
        ble/prompt/.escape-control-characters "${path%%/*}"
        ble/prompt/print "$ret"
        ble/prompt/print $'\e[38;2;180;158;218m/'
        path=${path#*/}
        ((++index))
    done
    if [[ ${1-} != parent ]]; then
        ble/prompt/.escape-control-characters "$path"
        ble/prompt/print $'\e[38;2;255;135;220m'"$ret"
    fi
}

function ble/prompt/backslash:starport/git {
    local git_base git_base_dir branch hash dirty_mark
    if ble/contrib/prompt-git/initialize; then
        if [[ ${1-} == classic && $STARPORT_COLOR == astronomy ]]; then
            local ret
            ble/contrib/prompt-git/describe-head check-dirty
            ble/prompt/print "   $ret"
            return
        fi
        ble/contrib/prompt-git/update-head-information
        ble/contrib/prompt-git/get-dirty-mark
        case $dirty_mark in
            '*') dirty_mark=' •' ;;
            '^') dirty_mark=' +' ;;
            '+') dirty_mark=' ?' ;;
        esac
        local label="${branch:-${hash:0:7}}$dirty_mark"
        if [[ ${1-} == pill ]]; then
            ble/prompt/print "  ${_starport_edge}${_starport_chip}  $label ${_starport_edge}"$'\e[0m'
        else
            ble/prompt/print "   $label"
        fi
    fi
}

function ble/prompt/backslash:starport/status {
    if (( _ble_edit_exec_lastexit )); then
        ble/prompt/print "exit $_ble_edit_exec_lastexit  "
    fi
}

function starport-theme {
    local name accent mint warm subtle canvas ink left right mark choices=
    while IFS='|' read -r name accent mint warm subtle canvas ink left right mark; do
        choices+=" $name"
        [[ $name == "${1-}" ]] && break
    done <<< "$_starport_presets"
    if [[ ! $name || $name != "${1-}" ]]; then
        printf 'Available themes%s\n' "$choices" >&2
        return 2
    fi
    accent="#$accent" mint="#$mint" warm="#$warm" subtle="#$subtle"
    canvas="#$canvas" ink="#$ink"
    local cursor=$accent
    if [[ $name == origin && $STARPORT_COLOR == astronomy ]]; then cursor=$ink; fi
    # Change the terminal defaults as well as the shell input line.
    printf '\033]10;%s\007\033]11;%s\007\033]12;%s\007' "$ink" "$canvas" "$cursor" >/dev/tty
    if [[ $STARPORT_COLOR == kaleidoscope ]]; then
        ble-face -s syntax_varname 'fg=#B7FB76'
        ble-face -s syntax_delimiter 'fg=#FFBC60,bold'
        ble-face -s syntax_param_expansion 'fg=#89ACFF'
    fi
    ble-face -s auto_complete "fg=$subtle"
    ble-face -s command_builtin "fg=$mint"
    ble-face -s command_function "fg=$mint"
    ble-face -s command_alias "fg=$mint"
    ble-face -s command_file "fg=$mint"
    ble-face -s syntax_quoted "fg=$accent"
    ble-face -s syntax_error "fg=$warm,underline"
    ble-face -s region "fg=$canvas,bg=$accent"
    # Tint only the active candidate. Keep the editable command on bare canvas.
    local tint='#' channel offset
    for offset in 1 3 5; do
        printf -v channel '%02X' "$(( (4 * 16#${canvas:offset:2} + 16#${accent:offset:2}) / 5 ))"
        tint+=$channel
    done
    ble-face -s filename_directory "fg=$mint"
    ble-face -s region_insert "fg=$ink"
    ble-face -s menu_filter_input "fg=$ink"
    ble-face -s menu_filter_fixed "fg=$mint"
    ble-face -s menu_complete_match "bold"
    ble-face -s menu_complete_selected "fg=$ink,bg=$tint,bold"
    local ret
    ble/color/spec2g "fg=$accent,bg=$tint"
    ble/color/g2sgr-ansi "$ret"
    _starport_focus=$ret
    ble/color/spec2g "fg=$mint"
    ble/color/g2sgr-ansi "$ret"
    _starport_edge=$ret
    ble/color/spec2g "fg=$canvas,bg=$mint"
    ble/color/g2sgr-ansi "$ret"
    _starport_chip=$ret
    if [[ $name == origin ]]; then
        bleopt prompt_ruler=''
        PS1="\n${left}\\g{} "
    else
        bleopt prompt_ruler=empty-line
        PS1="${left}\\g{} "
    fi
    [[ -z $right ]] || right+='\g{}'
    bleopt prompt_rps1="$right"
    bleopt prompt_ps1_final="\\g{fg=$subtle}${mark}\\g{} "
    bleopt prompt_rps1_final=' '
    FZF_CTRL_R_OPTS="--scheme=history --layout=reverse --height=65% --border=rounded --border-label='  HISTORY  ' --prompt='  Find  › ' --pointer='❯' --color=border:$accent,prompt:$accent,pointer:$accent,hl:$mint,hl+:$mint,fg+:$ink,bg+:$canvas,bg:$canvas,fg:$ink,info:$subtle"
}
starport-theme "$STARPORT_THEME" || starport-theme origin
ble-attach
