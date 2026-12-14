import json,hashlib,sys,os
src=r"C:\Dev\LUMINEXIS_data\corpus\nikon"; dst=r"C:\Dev\LUMINEXIS\tools\decode_matrix\work\files"
for e in json.load(open(src+r"\manifest.json")):
    f=e["file"]; i=f.index(":"); p=src+"\\"+f[:i]+":"+f[i+1:]
    b=open(p,"rb").read()
    open(dst+"\\"+f.replace(":","x"),"wb").write(b)
    print(e["camera"],len(b),hashlib.sha256(b).hexdigest()==e["sha256"])
