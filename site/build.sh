#!/bin/sh
# The website as published, into a folder: site/index.html with a
# release's version and tag filled in, how far each translation has got
# (crates/app/locales), the contributors from .all-contributorsrc, and
# its images (the round logo, a screenshot of the README's); and the user
# guide in guide/ (VitePress, site/guide).
#
#   site/build.sh v2026.12.7c _site
#
# The Site workflow runs it with the latest release; run it here to look
# at the site (needs jq and Node). It is made for /mapache/: serve the
# folder's parent with the folder named mapache.
set -eu
[ $# = 2 ] || { echo "usage: site/build.sh <tag> <folder>" >&2; exit 2; }
tag=$1
# The folder as given, from where it was run.
case $2 in
    /*) out=$2 ;;
    *) out=$PWD/$2 ;;
esac
cd "$(dirname "$0")/.."
mkdir -p "$out"
# One avatar each, linking to their profile; names and addresses escaped.
# The avatar asked at twice its size (s=), its address with or without a
# query already.
people=$(jq -r '.contributors[] | (.avatar_url + (if (.avatar_url | contains("?")) then "&" else "?" end) + "s=96") as $src
    | @html "<a href=\"\(.profile)\" title=\"\(.name)\"><img src=\"\($src)\" alt=\"\(.name)\" width=\"48\" height=\"48\" loading=\"lazy\"></a>"' .all-contributorsrc)
# How much of the interface each translation has, as the app counts it
# (i18n.rs): a text is translated when not fuzzy and every form has its
# translation; the percent rounded down. Named as the app names them
# (NAMES in i18n.rs); English first (the texts' own), then the most
# complete first, then by name.
names=$(sed -nE 's/^[[:space:]]*\("([A-Za-z-]+)", "([^"]+)"\),.*/\1\t\2/p' crates/app/src/i18n.rs)
langs=$({ printf '%s\t%s\n' 100 "$(printf '%s\n' "$names" | awk -F '\t' '$1 == "en" { print $2 }')"
for po in crates/app/locales/*.po; do
    code=$(basename "$po" .po)
    # English is the texts' own, listed above.
    [ "$code" = en ] && continue
    name=$(printf '%s\n' "$names" | awk -F '\t' -v c="$code" '$1 == c { print $2 }')
    NAME=${name:-$code} awk '
        function unq(l) { sub(/^[^"]*"/, "", l); sub(/"[[:space:]]*$/, "", l); return l }
        function flush(   k, ok) {
            if (seen && id != "") {
                total++
                ok = !fuzzy && n > 0
                for (k = 0; k < n; k++) if (len[k] == 0) ok = 0
                if (ok) done++
            }
            seen = 0; id = ""; fuzzy = 0; n = 0; cur = ""; split("", len)
        }
        /^#~/ { next }
        /^[[:space:]]*$/ { flush(); next }
        /^(#|msgctxt |msgid )/ && cur == "str" { flush() }
        /^#,.*fuzzy/ { fuzzy = 1 }
        /^#/ { seen = 1; next }
        /^msgctxt / { seen = 1; cur = "ctxt"; next }
        /^msgid_plural / { cur = "plural"; next }
        /^msgid / { seen = 1; cur = "id"; id = unq($0); next }
        /^msgstr/ { cur = "str"; k = n++; len[k] = length(unq($0)); next }
        /^"/ { s = unq($0); if (cur == "id") id = id s; else if (cur == "str") len[k] += length(s) }
        END { flush(); printf "%d\t%s\n", total ? int(done * 100 / total) : 0, ENVIRON["NAME"] }
    ' "$po"
done | sort -t "$(printf '\t')" -k1,1nr -k2,2f; } | awk -F '\t' '{
    gsub(/&/, "\\&amp;", $2); gsub(/</, "\\&lt;", $2)
    printf "<li><span>%s</span><span class=\"bar\"><i style=\"width: %d%%\"></i></span><span>%d%%</span></li>\n", $2, $1, $1
}')
PEOPLE=$people LANGS=$langs awk -v tag="$tag" -v version="${tag#v}" '
    /@CONTRIBUTORS@/ { print ENVIRON["PEOPLE"]; next }
    /@TRANSLATIONS@/ { print ENVIRON["LANGS"]; next }
    { gsub(/@TAG@/, tag); gsub(/@VERSION@/, version); print }
' site/index.html > "$out/index.html"
cp logo/mapache_logo_round.png "$out/mapache.png"
cp docs/images/madrid.webp "$out/madrid.webp"
# The guide (its packages installed the first time, and again when the
# lockfile changes).
cd site/guide
[ node_modules -nt package-lock.json ] || npm ci --no-audit --no-fund
npx vitepress build --outDir "$out/guide"
