#!/bin/sh
# Серверная часть «настроить свой сервер»: только POSIX sh и то, что есть в образах.
#   inspect                                    только чтение
#   country [адрес...]                         страна выхода сервера
#   install <порт> <sni> <url> <sha> [архив]   ставит; сбой на любом шаге убирает сделанное
#   remove                                     убирает только своё
# Строки для программы начинаются с «AR:», остальное программа не читает. Пароли сюда не передаются.
set -u
export LC_ALL=C PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:$PATH"
DIR=/opt/airoute
MARK=$DIR/.airoute
FWLOG=$DIR/firewall
NAME=airoute-proxy
UNIT=/etc/systemd/system/$NAME.service
INITD=/etc/init.d/$NAME
LOCK=/run/airoute.lock

say() { echo "AR:$1=$2"; }
fail() { say error "$1"; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }
need_root() { [ "$(id -u)" = 0 ] || fail need_root; }

arch() { case "$(uname -m)" in x86_64|amd64) echo amd64 ;; aarch64|arm64) echo arm64 ;; *) echo other ;; esac; }
init_kind() {
  if [ -d /run/systemd/system ]; then echo systemd
  elif has rc-service && [ -e /run/openrc/softlevel ]; then echo openrc
  else echo none; fi
}
# занят ли порт: /proc есть всегда, ss и netstat не везде. $1 порт, $2 tcp|udp
port_busy() {
  _hex=$(printf '%04X' "$1"); _st=0A; [ "$2" = udp ] && _st=07
  cat "/proc/net/$2" "/proc/net/${2}6" 2>/dev/null | awk -v p=":$_hex" -v s="$_st" 'index($2,p)==length($2)-4 && $4==s {f=1} END{exit !f}'
}
# кто занял: имя программы, если система его показывает
port_owner() {
  if has ss; then
    { ss -H -lntp "sport = :$1"; ss -H -lnup "sport = :$1"; } 2>/dev/null | sed -n 's/.*(("\([^"]*\)".*/\1/p' | head -n1
  elif has netstat; then
    # в Alpine ss нет: netstat даёт номер процесса, а имя берётся у самого процесса
    pid=$(netstat -lntup 2>/dev/null | sed -n "s/^[^ ]*  *[0-9]*  *[0-9]*  *[^ ]*:$1  *.* \([0-9][0-9]*\)\/.*/\1/p" | head -n1)
    cat "/proc/$pid/comm" 2>/dev/null
  fi
  return 0
}
fw_kind() {
  if has ufw && ufw status 2>/dev/null | grep -q '^Status: active'; then echo ufw
  elif has firewall-cmd && firewall-cmd --state >/dev/null 2>&1; then echo firewalld
  elif has nft && nft list ruleset 2>/dev/null | grep -qE 'hook input.*policy drop'; then echo nftables
  elif has iptables && iptables -S INPUT 2>/dev/null | grep -qE '^-P INPUT DROP|-j (REJECT|DROP)'; then echo iptables
  else echo none; fi
}
free_mb() { df -Pk "$1" 2>/dev/null | awk 'NR==2{print int($4/1024)}'; }
installed_port() { sed -n 's/^port=//p' "$DIR/client" 2>/dev/null | head -n1; }

# install и remove по одному: второй вход не мешает идущей установке
lock() { exec 9>"$LOCK" && flock -n 9 || fail busy; }

inspect() {
  ID=; VERSION_ID=
  [ -r /etc/os-release ] && . /etc/os-release
  say os "${ID:-unknown}"; say os_ver "${VERSION_ID:-}"; say arch "$(arch)"; say init "$(init_kind)"
  say mem_mb "$(awk '/^MemTotal:/{print int($2/1024)}' /proc/meminfo)"
  d=/opt; [ -d $d ] || d=/
  say disk_mb "$(free_mb $d)"
  [ -w $d ] || say read_only 1
  say firewall "$(fw_kind)"
  for t in flock sha256sum tar awk sed; do has $t || say missing "$t"; done
  [ -e "$LOCK" ] && has flock && ! flock -n "$LOCK" true 2>/dev/null && say running 1
  if [ -f $DIR/complete ] && [ -f $MARK ]; then
    say installed complete; say installed_port "$(installed_port)"
  elif [ -f $MARK ]; then say installed partial
  else
    [ -n "$(ls -A $DIR 2>/dev/null)" ] && say foreign "$DIR" # пустую папку уберёт install
    { [ -e $UNIT ] || [ -e $INITD ]; } && say foreign "$NAME"
    id airoute >/dev/null 2>&1 && say foreign airoute
  fi
  for p in 443 8443; do
    if port_busy $p tcp || port_busy $p udp; then say "busy$p" "$(port_owner $p)"; fi
  done
  say end 1
}

# Страна выхода глазами самих сервисов ИИ: адреса присылает программа.
country() {
  for u in "$@"; do
    if has curl; then body=$(curl -sS -m 10 "$u" 2>/dev/null)
    elif has wget; then body=$(wget -q -T 10 -O - "$u" 2>/dev/null)
    else body=; fi
    say country "$(printf '%s\n' "$body" | sed -n 's/^loc=\([A-Z][A-Z]\)$/\1/p' | head -n1)"
  done
  say end 1
}

fetch() { # url файл
  if has curl; then curl -fsSL --connect-timeout 10 --max-time 300 -o "$2" "$1"
  elif has wget; then wget -q -T 30 -O "$2" "$1"
  else return 127; fi
}

# Убирает только своё: имена постоянные, а при нашей метке всё под ними создано нами. Поэтому списка шагов,
# который мог бы пропасть при отключении питания, нет; записываются только правила брандмауэра: правило
# на тот же порт могло быть у хозяина и до нас.
wipe() {
  if [ -f $UNIT ]; then
    systemctl disable --now $NAME >/dev/null 2>&1; rm -f $UNIT
    systemctl daemon-reload; systemctl reset-failed $NAME >/dev/null 2>&1
  fi
  if [ -f $INITD ]; then rc-service $NAME stop >/dev/null 2>&1; rc-update del $NAME default >/dev/null 2>&1; rm -f $INITD; fi
  if [ -f $FWLOG ]; then
    while read -r kind rule; do
      case $kind in
        ufw) ufw delete allow "$rule" >/dev/null ;;
        firewalld-now) firewall-cmd -q --remove-port="$rule" ;;
        firewalld-saved) firewall-cmd -q --permanent --remove-port="$rule" ;;
      esac
    done < $FWLOG
  fi
  if id airoute >/dev/null 2>&1; then if has userdel; then userdel airoute; else deluser airoute; fi >/dev/null 2>&1; fi
  rm -rf "$DIR"; sync
}

remove() {
  need_root; lock
  rmdir $DIR 2>/dev/null
  if [ ! -f $MARK ]; then [ -e $DIR ] && fail not_ours; fail not_installed; fi
  wipe
  [ -e $DIR ] && fail remove
  say removed 1
}

note_fw() { echo "$1 $2" >> $FWLOG; sync; }

open_port() { # порт proto
  case $(fw_kind) in
    ufw)
      if ! ufw status | grep -qE "^$1/$2 +ALLOW"; then note_fw ufw "$1/$2"; ufw allow "$1/$2" comment airoute >/dev/null || fail firewall; fi ;;
    firewalld)
      # без --reload: он выбросил бы чужие несохранённые правила
      if ! firewall-cmd -q --query-port="$1/$2"; then note_fw firewalld-now "$1/$2"; firewall-cmd -q --add-port="$1/$2" || fail firewall; fi
      if ! firewall-cmd -q --permanent --query-port="$1/$2"; then note_fw firewalld-saved "$1/$2"; firewall-cmd -q --permanent --add-port="$1/$2" || fail firewall; fi ;;
  esac
}

listening() { port_busy "$1" tcp && port_busy "$1" udp; }

# служба слушает порт; на слабой машине первый запуск занимает до полуминуты
wait_listening() { # порт [код неудачи]
  i=0
  until listening "$1"; do
    i=$((i+1)); [ $i -gt 45 ] && fail "${2:-not_listening}"
    sleep 1
  done
}

start_service() {
  if [ "$INIT" = systemd ]; then systemctl daemon-reload && systemctl enable $NAME >/dev/null 2>&1 && systemctl restart $NAME
  # 9>&-: служба не должна унести с собой замок
  else rc-update add $NAME default >/dev/null && rc-service $NAME restart >/dev/null 9>&-; fi
}

# порт занят именно нашей службой: чужая программа на нём не в счёт
serving() {
  if [ "$INIT" = systemd ]; then systemctl is-active -q $NAME || return 1
  else rc-service $NAME status >/dev/null 2>&1 || return 1; fi
  listening "$1" || return 1
  case $(port_owner "$1") in ''|sing-box) ;; *) return 1 ;; esac
}

# Готовая установка: ключи и порт прежние, остановившаяся служба запускается снова.
# Отката здесь нет, поэтому любая неудача — broken: установка осталась на сервере.
resume() {
  port=$(installed_port)
  [ -n "$port" ] || fail broken
  say step service
  if ! serving "$port"; then
    start_service >/dev/null 2>&1 || fail broken
    wait_listening "$port" broken
    serving "$port" || fail broken
  fi
  say already 1
  show
}

show() {
  sed 's/^/AR:/' $DIR/client
  say cert "$(grep -v -- ----- $DIR/hy.crt | tr -d '\n')"
  say done 1
}

write_config() { # listen
  cat > $DIR/config.json <<EOF
{
  "log": {"level": "warn", "timestamp": true},
  "inbounds": [
    {"type": "vless", "tag": "reality", "listen": "$1", "listen_port": $PORT,
     "users": [{"uuid": "$uuid", "flow": "xtls-rprx-vision"}],
     "tls": {"enabled": true, "server_name": "$SNI",
       "reality": {"enabled": true, "handshake": {"server": "$SNI", "server_port": 443},
                   "private_key": "$priv", "short_id": ["$sid"]}}},
    {"type": "hysteria2", "tag": "hy2", "listen": "$1", "listen_port": $PORT,
     "users": [{"password": "$hy_pw"}], "obfs": {"type": "salamander", "password": "$obfs"},
     "tls": {"enabled": true, "certificate_path": "$DIR/hy.crt", "key_path": "$DIR/hy.key"}}
  ],
  "dns": {"servers": [{"type": "local", "tag": "local"}]},
  "outbounds": [{"type": "direct", "tag": "direct"}],
  "route": {"default_domain_resolver": "local", "rules": [
    {"action": "resolve"},
    {"ip_is_private": true, "action": "reject"},
    {"ip_cidr": [$(own_networks)], "action": "reject"}
  ]}
}
EOF
}

# Кроме частных сетей закрыты «этот хост», сеть провайдера (там же служебные адреса облаков) и адреса самого
# сервера: иначе через прокси были бы видны службы, закрытые брандмауэром снаружи.
own_networks() {
  printf '"0.0.0.0/8", "100.64.0.0/10"'
  has ip && ip -o addr show scope global 2>/dev/null | awk '{sub("/.*","",$4); if ($4 ~ /^[0-9a-fA-F.:]+$/) print $4}' |
    while read -r a; do case $a in *:*) printf ', "%s/128"' "$a" ;; *) printf ', "%s/32"' "$a" ;; esac; done
}

write_service() {
  if [ "$INIT" = systemd ]; then
    HOOKS=
    if [ "$(fw_kind)" = iptables ]; then
      for p in tcp udp; do
        r="INPUT -p $p --dport $PORT -m comment --comment airoute -j ACCEPT"
        HOOKS="$HOOKS
ExecStartPre=+/bin/sh -c 'iptables -C $r 2>/dev/null || iptables -I $r'
ExecStopPost=+-/bin/sh -c 'iptables -D $r'"
      done
    fi
    cat > $UNIT <<EOF
# Создано AIRoute. Удаляется кнопкой «Убрать с сервера».
[Unit]
Description=AIRoute proxy
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
User=airoute
ExecStart=$DIR/sing-box run -c $DIR/config.json$HOOKS
Restart=always
RestartSec=5
AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
RestrictNamespaces=yes
RestrictSUIDSGID=yes
LockPersonality=yes
RestrictRealtime=yes
SystemCallArchitectures=native
LimitNOFILE=65536
LogRateLimitIntervalSec=30
LogRateLimitBurst=200

[Install]
WantedBy=multi-user.target
EOF
    chmod 644 $UNIT
  else
    cat > $INITD <<EOF
#!/sbin/openrc-run
# Создано AIRoute.
supervisor=supervise-daemon
command=$DIR/sing-box
command_args="run -c $DIR/config.json"
command_user=airoute
capabilities="^cap_net_bind_service"
respawn_delay=5
respawn_max=0
depend() { need net; }
EOF
    chmod 755 $INITD
  fi
}

install() {
  PORT=$1 SNI=$2 URL=$3 SHA=$4 TARBALL=${5:-}
  need_root
  INIT=$(init_kind); [ "$INIT" = none ] && fail no_init
  lock
  if [ -f $DIR/complete ] && [ -f $MARK ]; then resume; return; fi
  # остаток прерванной установки: убрать и начать заново
  [ -f $MARK ] && wipe >/dev/null 2>&1
  rmdir $DIR 2>/dev/null # пустая папка: питание пропало между mkdir и меткой
  [ -e $DIR ] && fail dir_taken
  { [ -e $UNIT ] || [ -e $INITD ]; } && fail service_taken
  id airoute >/dev/null 2>&1 && fail user_taken
  { port_busy "$PORT" tcp || port_busy "$PORT" udp; } && fail port_busy
  d=/opt; [ -d $d ] || d=/
  free=$(free_mb $d); [ "${free:-0}" -ge 150 ] || fail no_space

  # обрыв связи не должен останавливать установку на полпути: она короткая, а следующий вход увидит готовое
  trap '' HUP PIPE
  trap 'exit 1' INT TERM
  # сначала убрать, потом сообщать: при оборванной связи сообщить уже некому
  trap 'code=$?; if [ $code != 0 ] && [ ! -f $DIR/complete ]; then wipe >/dev/null 2>&1; say rollback 1; fi' EXIT
  umask 077
  mkdir -p /opt && mkdir $DIR || fail read_only
  echo "airoute $(date -u +%s)" > $MARK; sync

  if [ -z "$TARBALL" ]; then
    say step download
    TARBALL=$DIR/sb.tgz
    fetch "$URL" "$TARBALL" || fail download
  else
    say step unpack
  fi
  have=$(sha256sum "$TARBALL" | cut -d' ' -f1)
  [ "$have" = "$SHA" ] || fail checksum
  inner=${URL##*/}; inner=${inner%.tar.gz}
  tar -xzf "$TARBALL" -C $DIR "$inner/sing-box" && mv "$DIR/$inner/sing-box" $DIR/sing-box && rmdir "$DIR/$inner" || fail unpack
  rm -f "$TARBALL"
  # tar от root сохраняет чужой uid из архива: тогда обычный пользователь с этим номером смог бы подменить программу
  chown 0:0 $DIR/sing-box; chmod 755 $DIR/sing-box; chmod 755 $DIR
  $DIR/sing-box version >/dev/null || fail binary

  say step user
  if has useradd; then useradd -r -M -d /nonexistent -s /usr/sbin/nologin airoute || fail user
  else adduser -S -D -H -s /sbin/nologin airoute || fail user; fi
  id airoute >/dev/null 2>&1 || fail user

  say step keys
  uuid=$($DIR/sing-box generate uuid) || fail keys
  kp=$($DIR/sing-box generate reality-keypair) || fail keys
  priv=$(echo "$kp" | awk '/PrivateKey/{print $2}'); pub=$(echo "$kp" | awk '/PublicKey/{print $2}')
  sid=$($DIR/sing-box generate rand --hex 8) || fail keys
  hy_pw=$($DIR/sing-box generate rand --hex 16) || fail keys
  obfs=$($DIR/sing-box generate rand --hex 16) || fail keys
  { [ -n "$uuid" ] && [ -n "$priv" ] && [ -n "$pub" ]; } || fail keys
  # сертификат Hysteria2 самоподписанный, клиент закрепляет его
  tls=$($DIR/sing-box generate tls-keypair "$SNI" -m 120) || fail keys
  echo "$tls" | sed -n '/BEGIN PRIVATE/,/END PRIVATE/p' > $DIR/hy.key
  echo "$tls" | sed -n '/BEGIN CERT/,/END CERT/p' > $DIR/hy.crt

  say step config
  listen=0.0.0.0
  if grep -q . /proc/net/if_inet6 2>/dev/null && [ "$(cat /proc/sys/net/ipv6/bindv6only 2>/dev/null)" != 1 ]; then listen=::; fi
  write_config "$listen"
  printf 'uuid=%s\npbk=%s\nsid=%s\nport=%s\nhy_password=%s\nobfs=%s\n' "$uuid" "$pub" "$sid" "$PORT" "$hy_pw" "$obfs" > $DIR/client
  chown airoute $DIR/config.json $DIR/hy.key $DIR/hy.crt
  chmod 600 $DIR/config.json $DIR/hy.key $DIR/hy.crt
  $DIR/sing-box check -c $DIR/config.json || fail config

  say step service
  write_service
  start_service || fail service

  say step firewall
  kind=$(fw_kind)
  case $kind in ufw|firewalld) open_port "$PORT" tcp; open_port "$PORT" udp ;; esac

  say step verify
  wait_listening "$PORT"
  sync; : > $DIR/complete; sync
  show
}

case ${1:-} in
  inspect) inspect ;;
  country) shift; country "$@" ;;
  install) [ $# -ge 5 ] || fail usage; install "$2" "$3" "$4" "$5" "${6:-}" ;;
  remove) remove ;;
  *) fail usage ;;
esac
