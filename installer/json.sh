# Reading the settings without Python: the value of a top-level key of a JSON file, in awk, for any
# formatting. A string comes out without its quotes, a number or true/false as written, an array one
# element per line. Exit 1: no such key or no such file. Sourced by install.sh; defines only.
# shellcheck shell=bash

json_field() { # file key
  [[ -r $1 ]] || return 1
  LC_ALL=C awk -v want="$2" '
    function ws(c) { return c == " " || c == "\t" || c == "\r" || c == "\n" }
    function skip_ws() { while (i <= n && ws(substr(s, i, 1))) i++ }
    function hex4(h,   k, ch, v, p) {
      v = 0
      for (k = 1; k <= 4; k++) {
        ch = substr(h, k, 1)
        p = index("0123456789abcdefABCDEF", ch)
        if (p == 0) return -1
        if (p > 16) p -= 6
        v = v * 16 + (p - 1)
      }
      return v
    }
    function utf8(cp) {
      if (cp < 0) return "?"
      if (cp < 128) return sprintf("%c", cp)
      if (cp < 2048) return sprintf("%c%c", 192 + int(cp / 64), 128 + (cp % 64))
      return sprintf("%c%c%c", 224 + int(cp / 4096), 128 + (int(cp / 64) % 64), 128 + (cp % 64))
    }
    function str(   c, e, out, cp) {
      out = ""; i++
      while (i <= n) {
        c = substr(s, i, 1)
        if (c == "\\") {
          e = substr(s, i + 1, 1)
          if (e == "n") out = out "\n"
          else if (e == "t") out = out "\t"
          else if (e == "r") out = out "\r"
          else if (e == "b") out = out "\b"
          else if (e == "f") out = out "\f"
          else if (e == "\"" || e == "\\" || e == "/") out = out e
          else if (e == "u") {
            cp = hex4(substr(s, i + 2, 4))
            out = out utf8(cp)
            i += 4
          }
          else out = out "\\" e
          i += 2
          continue
        }
        if (c == "\"") { i++; return out }
        out = out c; i++
      }
      return out
    }
    function tok(   b) {
      b = i
      while (i <= n) {
        c = substr(s, i, 1)
        if (c == "," || c == "}" || c == "]" || ws(c)) break
        i++
      }
      return substr(s, b, i - b)
    }
    function skip(   c, d) {
      c = substr(s, i, 1)
      if (c == "\"") { str(); return }
      if (c != "{" && c != "[") { tok(); return }
      d = 0
      while (i <= n) {
        c = substr(s, i, 1)
        if (c == "\"") { str(); continue }
        if (c == "{" || c == "[") d++
        else if (c == "}" || c == "]") { d--; if (d == 0) { i++; return } }
        i++
      }
    }
    function show(   c) {
      c = substr(s, i, 1)
      if (c == "\"") { print str(); return }
      if (c == "{") { print "{}"; return }
      if (c != "[") { print tok(); return }
      i++
      while (i <= n) {
        skip_ws(); c = substr(s, i, 1)
        if (c == "]" || c == "}" || c == "") return
        if (c == ",") { i++; continue }
        if (c == "\"") print str()
        else if (c == "{" || c == "[") skip()
        else {
          v = tok()
          if (v == "") return
          print v
        }
      }
    }
    BEGIN { RS = "\001"; rc = 1 }
    {
      s = $0; n = length(s); i = 1
      skip_ws()
      if (substr(s, i, 1) != "{") exit
      i++
      while (i <= n) {
        skip_ws()
        c = substr(s, i, 1)
        if (c == ",") { i++; continue }
        if (c != "\"") exit
        k = str()
        skip_ws()
        if (substr(s, i, 1) != ":") exit
        i++; skip_ws()
        if (k == want) { show(); rc = 0; exit }
        skip()
      }
    }
    END { exit rc }
  ' "$1"
}
# true when the value is true, a non-zero number or a non-empty string
json_true() { local v; v="$(json_field "$1" "$2")" && [[ -n $v && $v != false && $v != 0 && $v != null ]]; }
