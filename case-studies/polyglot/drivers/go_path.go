// Batch-oracle driver for Go's standard library `path` package.
package main

import (
	"bufio"
	"encoding/json"
	"os"
	"path"
)

type req struct {
	ID   uint64            `json:"id"`
	Fn   string            `json:"fn"`
	Args []json.RawMessage `json:"args"`
}

func str(r req, i int) string { var s string; _ = json.Unmarshal(r.Args[i], &s); return s }

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<26)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	enc := json.NewEncoder(out)
	enc.SetEscapeHTML(false)
	for in.Scan() {
		var r req
		if json.Unmarshal(in.Bytes(), &r) != nil {
			continue
		}
		var ok any
		switch r.Fn {
		case "Clean":
			ok = path.Clean(str(r, 0))
		case "Base":
			ok = path.Base(str(r, 0))
		case "Dir":
			ok = path.Dir(str(r, 0))
		case "Ext":
			ok = path.Ext(str(r, 0))
		case "IsAbs":
			ok = path.IsAbs(str(r, 0))
		case "Split":
			d, f := path.Split(str(r, 0))
			ok = []string{d, f}
		case "Join":
			var elems []string
			_ = json.Unmarshal(r.Args[0], &elems)
			ok = path.Join(elems...)
		case "Match":
			m, err := path.Match(str(r, 0), str(r, 1))
			var e any
			if err != nil {
				e = err.Error()
			}
			ok = map[string]any{"matched": m, "err": e}
		default:
			_ = enc.Encode(map[string]any{"id": r.ID, "error": "unknown fn: " + r.Fn})
			continue
		}
		_ = enc.Encode(map[string]any{"id": r.ID, "ok": ok})
	}
}
