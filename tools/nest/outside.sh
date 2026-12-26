# `yami outside off` puts the files of other programs back byte for byte (sourced by tools/nest.sh).
export GSETTINGS_BACKEND=memory
mkdir -p "$HOME/.config/kitty"
printf 'font_size 13\n# mine\n' >"$HOME/.config/kitty/kitty.conf"
cp "$HOME/.config/kitty/kitty.conf" "$HOME/before"
yami-shell config set themeApps '["kitty","gtk"]'
wait_for 'grep -q yami.conf "$HOME/.config/kitty/kitty.conf"' 60
check "kitty is themed" grep -q '^include yami.conf' "$HOME/.config/kitty/kitty.conf"
yami-shell outside off >/dev/null
sleep 1
check "kitty.conf is back" cmp -s "$HOME/before" "$HOME/.config/kitty/kitty.conf"
check "a backup was taken" compgen -G "$HOME/.local/share/yami/backups/*-manual.json"
check "nothing but the compositor line is left" test "$(yami-shell outside | grep -c '\.config')" -le 1
