#!/usr/bin/env bash
# Cut the captures scripts/capture-frames.sh left into shorter captures of the
# same names, for an encoder measured on a part of each.
#
#   ./scripts/capture-samples.sh [--captures DIR] [--out DIR] [--frames N] [--clean]
#
# For every capture in `--captures` (dist/captures), `--out`
# (dist/capture-samples) gets `--frames` (120) frames of it under its name,
# cut by `wlcap trim --frames` from the capture's longest run of a size.
# Where `wlcap` places the cut it is past the whole pictures that open the
# run where nothing follows them for over a second: a quiet scenario's
# (still, uncover) first N, and a busy one's the N
# in a row whose frames said the most pixels changed, a whole picture
# counting as none, the earliest where
# several tie. The terminal's, the video's and the window's N start at a
# frame set for a capture of that name (`chosen` below), and that is all
# the script holds them to: the name, and that the capture has N frames
# from there. The frames were picked in the captures the artifacts keep,
# for 120 of them: the terminal's by eye, from just before a 40-line output
# to a second and a half after a page printed across the screen; the
# video's and the window's the 120 that end before the keyframe asked at
# 10 s, the clip four seconds into its drive and most of the picture moving
# (every frame of a video says the same of the picture changed, the whole
# of it full screen or the window's, so the busiest would be the earliest,
# the car still pulling away). In another capture of the name, or at
# another N, the cut starts at the same frame and is of what is there, the
# run's opening pictures with it where it starts among them. The
# cut's first frame is a whole picture with a keyframe asked, the picture as
# it stood, and the rest are as the session handed them to its encoder. A
# capture whose longest run is N frames or fewer is copied whole, and so is
# one `wlcap` places the cut of that has fewer than N from where it moves
# (with N exactly, those are its cut; a cut from a set frame is taken where
# the run has N from that frame, whatever of them moves); and so are walk,
# whose frames slow and come back over all of it, a cut keeping only the
# slowing, mixed, minutes at the desk of which a cut
# would keep only the busiest, the video full screen, and small and many,
# whose parts are found by their seconds. A README.md says what this run put
# there, and of each sample how it was cut. Nothing in `--out` is removed
# unless `--clean` is given, which first empties it of captures. Needs cargo
# and zstd on the path.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
captures="${here}/dist/captures"
out="${here}/dist/capture-samples"
frames=120
clean=""
while [[ $# -gt 0 ]]; do
	case "$1" in
		--captures) captures="$2"; shift 2 ;;
		--out) out="$2"; shift 2 ;;
		--frames) frames="$2"; shift 2 ;;
		--clean) clean=1; shift ;;
		*) echo "$0: $1: not a flag" >&2; exit 2 ;;
	esac
done
# The quiet scenarios of docker/capture/run.sh; every other is busy.
quiet=" terminal still uncover "
# The cuts chosen, `name from`: the frame their N start at, which the
# terminal's 2026-10-13 captures put 3.5 s before the for loop's output, and
# the video's and the window's 2026-12-01 captures of DrivingPOV 120 before
# the keyframe asked at 10 s. A frame number, taken as it is: nothing looks
# for that output or that keyframe in the capture it is applied to. The explosions clip's captures before them,
# kept in the artifacts' `explosions/`, were cut where their own README
# says.
chosen="
terminal-1280x800 82
terminal-1440x900 85
terminal-1600x1000 83
terminal-1920x1080 84
terminal-2048x1536@2 83
terminal-2560x1600@2 83
terminal-2880x1800@2 82
terminal-3200x2000@2 82
terminal-3456x2168@2 81
terminal-3840x2160@2 79
video-1280x800 124
video-1440x900 122
video-1600x1000 117
video-1920x1080 113
video-2048x1536@2 104
video-2560x1600@2 89
video-2880x1800@2 96
video-3200x2000@2 89
video-3456x2168@2 80
video-3840x2160@2 76
window-1280x800 127
window-1440x900 127
window-1600x1000 125
window-1920x1080 123
window-2048x1536@2 121
window-2560x1600@2 116
window-2880x1800@2 113
window-3200x2000@2 107
window-3456x2168@2 105
window-3840x2160@2 99
"
# The scenarios copied whole, whatever their length.
whole=" walk mixed small many "

log() { printf '%s %s\n' "$(date +%T)" "$*" >&2; }

command -v zstd >/dev/null || { echo "$0: zstd is not on the path" >&2; exit 1; }
shopt -s nullglob
all=("$captures"/*.wlcap.zst)
shopt -u nullglob
[[ ${#all[@]} -gt 0 ]] || { echo "$0: no *.wlcap.zst in $captures: run scripts/capture-frames.sh" >&2; exit 1; }

cargo build --release --manifest-path "${here}/Cargo.toml" -p wlshare --example wlcap
wlcap="${here}/target/release/examples/wlcap"

mkdir -p "$out"
[[ -z "$clean" ]] || rm -f "$out"/*.wlcap.zst
rows=""
for capture in "${all[@]}"; do
	name="$(basename "$capture")"
	scenario="${name%%-*}"
	# `WxH: frames A..B, ...` for each run of a size.
	info="$("$wlcap" info "$capture")"
	total="$(head -n 1 <<<"$info" | cut -d' ' -f1)"
	# The longest run, the earliest of the longest: its frames, and its
	# first and last.
	read -r longest first last < <(sed -n 's/.*: frames \([0-9]*\)\.\.\([0-9]*\),.*/\1 \2/p' <<<"$info" | awk '{ n = $2 - $1 + 1; if (n > most) { most = n; a = $1; b = $2 } } END { print most, a, b }')
	cut=whole
	if [[ "$longest" -gt "$frames" && "$whole" != *" $scenario "* ]]; then
		from="$(awk -v name="${name%.wlcap.zst}" '$1 == name { print $2 }' <<<"$chosen")"
		# A cut is chosen for the capture it was chosen in: a capture of
		# that name with another clip or another length may not have those
		# frames, and is cut by its scenario's rule.
		if [[ -n "$from" ]] && ((from < first || from + frames - 1 > last)); then
			log "$name: frames $first..$last do not hold the $frames chosen from $from, so it is cut as any $scenario"
			from=""
		fi
		if [[ -n "$from" ]]; then
			cut=chosen how=(--from "$from")
		elif [[ "$quiet" == *" $scenario "* ]]; then
			cut=first how=()
		else
			cut=busiest how=(--busiest)
		fi
		said="$(mktemp)"
		if "$wlcap" trim "$capture" --out "$out/$name" --frames "$frames" "${how[@]}" >/dev/null 2>"$said"; then
			# `wlcap: trim: frames A..B`
			window="$(sed -n 's/.*: frames \([0-9]*\)\.\.\([0-9]*\)$/\1–\2/p' "$said") of $total"
		elif grep -q "from where it moves, is [0-9]* frames .* short of the $frames asked" "$said"; then
			# Its run is over N frames and what moves of it is not: wlcap
			# counts a run past the whole pictures that open it where
			# nothing follows them for over a second. It is here whole, as
			# a run of N or fewer is.
			log "$name: $(sed 's/^wlcap: [^:]*: //' "$said"), so it is copied whole"
			cut=whole
		else
			cat "$said" >&2
			rm -f "$said"
			exit 1
		fi
		rm -f "$said"
	fi
	if [[ "$cut" == whole ]]; then
		cp "$capture" "$out/$name.part" && mv "$out/$name.part" "$out/$name"
		window="all $total"
	fi
	rows+="| \`$name\` | $window | $cut | $(du -h "$out/$name" | cut -f1) |"$'\n'
	log "$name: $window, $cut"
done
{
	echo "# Capture samples"
	echo
	echo "The captures of what a wlshare session handed its video encoder, cut to $frames frames each by \`scripts/capture-samples.sh\` in the wlshare repository on $(date -u +%Y-%m-%d), under the names of the captures they are cut from, for an encoder measured on a part of each. What the scenarios are is in the README.md beside the captures."
	echo
	echo "Each is cut from the capture's longest run of a size, and its row says how. \`first\` and \`busiest\` are placed by \`wlcap\`, past the whole pictures that open the run where nothing follows them for over a second: \`first\`, the first $frames frames from there, a quiet scenario's (still, uncover); \`busiest\`, the $frames in a row from there whose frames said the most pixels changed, a whole picture counting as none, the earliest where several tie, a busy scenario's. \`chosen\`: the $frames from the frame the script has for a capture of that name (\`chosen\` in it), which is all the word says: the frame was picked in the capture the artifacts keep under that name, for 120 frames, where the terminal's run from just before the for loop's 40 lines of output to a second and a half after the page printed across the screen, and the video's and the window's end before the keyframe asked at 10 s, the clip four seconds into its drive and most of the picture moving, since every frame of a video says the same of the picture changed and the busiest would be the earliest, the car still pulling away. In another capture of the name, or at another count than 120, the cut starts at that frame and is of what is there, the run's opening pictures with it where it starts among them; one whose run does not have $frames frames from it is cut as its scenario's others are, and its row says that. \`whole\`: the capture as it is, where its longest run is $frames frames or fewer, or it was \`wlcap\`'s to place the cut of and fewer than $frames of the run are from where it moves, and walk, whose frames slow and come back over all of it, mixed, minutes at the desk, and small and many, the small movements of a desk one kind at a time and several at once, their parts found by their seconds. A cut's first frame is a whole picture with a keyframe asked, the picture as it stood, its times are counted from it, and every frame after is as captured."
	echo
	echo "| Capture | Frames | Cut | Size |"
	echo "|---|---|---|---|"
	printf '%s' "$rows"
} >"$out/README.md"
log "== $out"
