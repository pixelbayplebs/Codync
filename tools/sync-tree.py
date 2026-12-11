"""Mirrors folder SRC into DST like `rsync -rlpc --delete --exclude=node_modules`, for systems without rsync (Windows
Git Bash, used by .githooks/pre-commit): a file whose bytes are unchanged keeps its time, so builds redo only what
changed."""
import filecmp, os, shutil, sys


def mirror(src, dst):
    keep = set()
    for root, dirs, files in os.walk(src):
        dirs[:] = [d for d in dirs if d != "node_modules"]
        rel = os.path.relpath(root, src)
        os.makedirs(os.path.join(dst, rel), exist_ok=True)
        keep.add(os.path.normpath(rel))
        for f in files:
            a, b = os.path.join(root, f), os.path.join(dst, rel, f)
            keep.add(os.path.normpath(os.path.join(rel, f)))
            if not (os.path.isfile(b) and filecmp.cmp(a, b, shallow=False)):
                shutil.copy2(a, b)
    for root, dirs, files in os.walk(dst, topdown=False):
        dirs[:] = [d for d in dirs if d != "node_modules"]
        rel = os.path.relpath(root, dst)
        if any(p == "node_modules" for p in rel.split(os.sep)):
            continue
        for f in files:
            if os.path.normpath(os.path.join(rel, f)) not in keep:
                os.remove(os.path.join(root, f))
        if os.path.normpath(rel) not in keep and not os.listdir(root):
            os.rmdir(root)


if __name__ == "__main__":
    mirror(sys.argv[1], sys.argv[2])
