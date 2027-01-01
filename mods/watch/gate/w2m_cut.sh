# Sourced by w2m.sh (W2M_STEP=cut), in the running game: every sky face of REC captured again from its recorded eye, the near plane at each N of CUTS
# blocks (0: the game's own, the baseline to compare with, as the walk's own faces are from another run), one recording per N: <work>/river-blend-sky-nN.rec.
REC=${REC:-$W/river-blend-sky.rec}
CUTS=${CUTS:-0 11 18}
[ -s "$REC" ] || fail "no recording $REC, run W2M_STEP=river"
host_build
rm -rf "$W/cut"
for n in $CUTS; do mkdir -p "$W/cut/n$n"; done
python -I -c '
import sys
sys.path.insert(0, sys.argv[1])
import record
faces = [record.far(body) for _, kind, body in record.records(sys.argv[2]) if kind == record.TO_WATCH and body[32] == 6]
for ident, face, _, _, eye, offset, _, _ in faces:
    if offset == 0:
        for n in sys.argv[4:]:
            print(*eye, face, n, f"{sys.argv[3]}/n{n}/{ident}.jpg")
' "$(win "$MOD/gate")" "$(win "$REC")" "$(win "$W/cut")" $CUTS | tr -d '\r' > "$W/cut/list.txt"
m "recapture $(win "$W/cut/list.txt")"
await "RECAPTURE done" 1 900 >/dev/null
echo "note $(said 'RECAPTURE faces=' | sed 's/^\[watch\] //')"
for n in $CUTS; do
  "$EXE" recut "$(win "$REC")" "$(win "$W/cut/n$n")" "$(win "$W/river-blend-sky-n$n.rec")" | sed 's/^/note /'
done
want=$(wc -l < "$W/cut/list.txt"); got=$(ls "$W"/cut/n*/*.jpg | wc -l)
verdict "$([ "$want" -gt 0 ] && [ "$got" = "$want" ] && echo 1)" "sky faces captured again: $got of $want"
