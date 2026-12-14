import json, re, struct
dt = json.load(open("dt_results.json")); rw = {json.loads(l)["file"]: json.loads(l) for l in open("rawler.jsonl")}
rows = []
for f, r in dt.items():
    x = rw[f]; o = {"file": f}
    o["rawler"] = None if not x["decoded"] else dict(w=x["width"], h=x["height"], crop=x["crop"], active=x["active"], black=x["black"][0], white=x["white"][0], wb=[round(v/x["wb"][1], 5) for v in x["wb"][:3]])
    o["dt_ok"] = r["ok"]; o["dt_secs"] = round(r["secs"], 2)
    if r["ok"]:
        o["dt_shape_wh"] = [r["shape"][1], r["shape"][0]]
        h = {m.group(1): m.group(2) for m in re.finditer(r'darktable:operation="(\w+)"[^>]*?darktable:params="(\w+)"', r["xmp"])}
        L, T, R, B = struct.unpack("<4i", bytes.fromhex(h["rawprepare"][:32]))
        bl = struct.unpack("<4H", bytes.fromhex(h["rawprepare"][32:48])); wp = struct.unpack("<H", bytes.fromhex(h["rawprepare"][48:52]))[0]
        t = struct.unpack("<4f", bytes.fromhex(h["temperature"][:32]))
        e = struct.unpack("<iffffii", bytes.fromhex(h["exposure"]))
        o["dt"] = dict(rawprepare_crop_LTRB=[L, T, R, B], black=list(bl), white=wp, wb=[round(v/t[1], 5) for v in t[:3]], wb_raw=[round(v, 5) for v in t], exposure=list(e))
        if x["decoded"]:
            o["dim_match_crop"] = None
            full = (x["width"], x["height"]); c = x["crop"]
            dtw, dth = o["dt_shape_wh"]
            o["dt_dims_vs_rawler_full"] = [dtw-full[0], dth-full[1]]
            o["dt_dims_vs_rawler_crop"] = [dtw-c[2], dth-c[3]]
            o["wb_maxdiff"] = max(abs(a-b) for a, b in zip(o["rawler"]["wb"], o["dt"]["wb"]))
    rows.append(o)
json.dump(rows, open("matrix.json", "w"), indent=1)
for o in rows:
    print(o["file"][:30], o["dt_ok"], o["dt_secs"], o.get("dt_shape_wh"), o.get("dt", {}).get("rawprepare_crop_LTRB"), o.get("dt", {}).get("black"), o.get("dt", {}).get("white"), "| rw", o["rawler"] and (o["rawler"]["black"], o["rawler"]["white"]), o.get("dt_dims_vs_rawler_full"), o.get("dt_dims_vs_rawler_crop"))
    print("   wb dt", o.get("dt", {}).get("wb"), "rw", o["rawler"] and o["rawler"]["wb"], "maxdiff", o.get("wb_maxdiff"), "exp", o.get("dt", {}).get("exposure"))
