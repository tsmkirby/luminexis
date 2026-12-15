"""Recover gcc's association at every float statement of the shipped `rcd_demosaic`.

`-O3 -ffast-math` reassociates and SLP-vectorises, so each statement in `rcd.c` comes out as a
specific binary tree, and the same source statement can get *different* trees at different call
sites (the unrolled copies of the horizontal pass each have their own). Transcribing the
lowering therefore needs the tree at each statement, not one rule for the file.

`-fdump-tree-optimized` from `cref/build_real_tu_dump.cmd` prints those trees, and P4-37 §1
showed that command's object is byte-identical to the one that ships, so the trees are the
shipped tree. `atoms.py` shows them with leaves named by raw byte offset from whichever pointer
gcc hoisted, which does not say which tap a leaf is.

This groups the leaves by the pointer they are addressed from - gcc hoists one cursor per array
per loop, so a group *is* an array - and then names each leaf by its byte offset relative to
that group's lowest leaf. That is enough to read the association off and to match the leaves to
the source statement's own operands, and it needs no symbol dataflow.

    python cref/probe/forest.py --list                 # blocks, with the names they define
    python cref/probe/forest.py --bb 101               # every statement in a block, resolved
    python cref/probe/forest.py --tag N_Grad           # statements gcc labels as one intermediate
    python cref/probe/forest.py --sqrf                 # the seven-tap high passes
    python cref/probe/forest.py --raw --bb 144         # the GIMPLE text itself
"""

import os
import re
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DUMP = os.path.join(CRATE, 'cref', 'probe', 'tu.optimized')
FN = 'rcd_demosaic._omp_fn.0'
W = 112  # DT_RCD_TILESIZE, in floats per row

BB_RE = re.compile(r'^  <bb (\d+)>')
ASSIGN_RE = re.compile(r'^([\w.$]+)\s*=\s*(.+);$')
PHI_RE = re.compile(r'^# ([\w.$]+)\s*=\s*PHI <(.+)>$')
DEBUG_RE = re.compile(r'^# DEBUG (\w+) => (.+)$')
MEM_RE = re.compile(r'MEM\[\((?:const )?float \*\)(.*?)\]')
VEC_MEM_RE = re.compile(r'MEM <vector\((\d+)\) float> \[\(float \*\)(.*?)\]')
NUM_RE = re.compile(r'^-?(?:\d+\.\d*(?:e[-+]\d+)?|\d+(?:e[-+]\d+)?)')
CAST_RE = re.compile(r'^\((?:void|float|const float|unsigned long long|long long unsigned int|'
                     r'long unsigned int|sizetype|ssizetype|unsigned int|int|char|'
                     r'unsigned char|_Bool)\s*\*?\)\s*')

CONST = {
    '1.00000001335143196001808973960578441619873046875e-10': 'epssq',
    '9.99999974737875163555145263671875e-6': 'eps',
    '5.0000000000000000000000000000000000000000e-1': '0.5',
    '2.5000000000000000000000000000000000000000e-1': '0.25',
}

# What the dump's own `# DEBUG <source> => <ssa>` lines say each hoisted pointer is. Used only
# to *label* a group for the reader; the arithmetic does not depend on it.
ARRAY_OF = {}


def split_top(text):
    parts, depth, start = [], 0, 0
    for i, c in enumerate(text):
        if c in '(<[{':
            depth += 1
        elif c in ')>]}':
            depth -= 1
        elif c == ',' and depth == 0:
            parts.append(text[start:i])
            start = i + 1
    parts.append(text[start:])
    return [p.strip() for p in parts]


def strip_consts(text):
    """`_1717 + 448B` -> ('_1717', 448); `_997 + 50176B + ivtmp.5 * 8` -> (`_997 + ivtmp.5 * 8`, 50176)."""
    total = 0
    out = text
    while True:
        m = re.search(r'([-+])\s*(\d+)B(?=\s*(?:[-+]|$))', out)
        if not m:
            break
        total += int(m.group(2)) * (-1 if m.group(1) == '-' else 1)
        rest = out[m.end():].strip()
        if not rest:
            out = out[:m.start()].strip()
        elif rest[0] in '+-':
            out = (out[:m.start()] + rest).strip()
        else:
            out = (out[:m.start()] + ' + ' + rest).strip()
    out = re.sub(r'^\s*\+\s*', '', out).strip()
    out = re.sub(r'[+-]\s*$', '', out).strip()
    return out, total


class Func:
    def __init__(self):
        lines = open(DUMP, encoding='utf-8', errors='replace').read().splitlines()
        start = next(i for i, l in enumerate(lines)
                     if l.startswith(';; Function ') and '(%s,' % FN in l)
        end = next((j for j in range(start + 1, len(lines))
                    if lines[j].startswith(';; Function ')), len(lines))
        self.order = []
        self.stmts = {}   # bb -> [(lhs, rhs)]
        self.defs = {}    # (bb, name) -> rhs
        self.phis = {}    # (bb, name) -> [(value, pred)]
        self.debug = {}   # (bb, source name) -> expression
        bb = None
        for l in lines[start + 1:end]:
            m = BB_RE.match(l)
            if m:
                bb = int(m.group(1))
                self.order.append(bb)
                self.stmts[bb] = []
                continue
            if bb is None:
                continue
            s = l.strip()
            if not s:
                continue
            pm = PHI_RE.match(s)
            if pm:
                args = []
                for part in split_top(pm.group(2)):
                    mm = re.match(r'^(.*)\((\d+)\)$', part)
                    if mm:
                        args.append((mm.group(1).strip(), int(mm.group(2))))
                self.phis[(bb, pm.group(1))] = args
                continue
            dm = DEBUG_RE.match(s)
            if dm:
                self.debug[(bb, dm.group(1))] = dm.group(2).strip()
                continue
            if s.startswith('#'):
                continue
            am = ASSIGN_RE.match(s)
            if am:
                self.defs[(bb, am.group(1))] = am.group(2).strip()
                self.stmts[bb].append((am.group(1), am.group(2).strip()))
            elif s.startswith(('if ', 'goto ', 'return')):
                self.stmts[bb].append(('#flow', s))
        self.by_name = {}
        for (bb, n), v in self.defs.items():
            self.by_name.setdefault(n, (bb, v))


# ---------------------------------------------------------------------------------------------
# GIMPLE -> parseable text


def normalize(text):
    """Rewrite gcc's `<EXPR>` and `{...}` forms into call syntax."""
    out = []
    i = 0
    while i < len(text):
        m = re.match(r'(ABS_EXPR|MAX_EXPR|MIN_EXPR|NEGATE_EXPR)\s*<', text[i:])
        if m:
            j = text.index('<', i) + 1
            depth, k = 1, j
            while k < len(text) and depth:
                if text[k] in '<([{':
                    depth += 1
                elif text[k] in '>)]}':
                    depth -= 1
                k += 1
            inner = text[j:k - 1]
            name = {'ABS_EXPR': 'abs', 'MAX_EXPR': 'max', 'MIN_EXPR': 'min',
                    'NEGATE_EXPR': 'neg'}[m.group(1)]
            args = split_top(inner) if name in ('max', 'min') else [inner]
            out.append('%s(%s)' % (name, ', '.join(normalize(a) for a in args)))
            i = k
            continue
        m = re.match(r'\.REDUC_PLUS\s*\(', text[i:])
        if m:
            j = i + m.end()
            depth, k = 1, j
            while k < len(text) and depth:
                if text[k] in '([{':
                    depth += 1
                elif text[k] in ')]}':
                    depth -= 1
                k += 1
            out.append('reduc(%s)' % normalize(text[j:k - 1]))
            i = k
            continue
        if text[i] == '{':
            depth, k = 1, i + 1
            while k < len(text) and depth:
                if text[k] in '([{':
                    depth += 1
                elif text[k] in ')]}':
                    depth -= 1
                k += 1
            out.append('vec(%s)' % ', '.join(normalize(a) for a in split_top(text[i + 1:k - 1])))
            i = k
            continue
        out.append(text[i])
        i += 1
    return ''.join(out)


class Parser:
    def __init__(self, text):
        self.t = text
        self.i = 0

    def skip(self):
        while self.i < len(self.t) and self.t[self.i] in ' \t\n':
            self.i += 1

    def peek(self):
        self.skip()
        return self.t[self.i] if self.i < len(self.t) else '\0'

    def expect(self, ch):
        if self.peek() != ch:
            raise ValueError('expected %r at %d in %r' % (ch, self.i, self.t[:90]))
        self.i += 1

    def expr(self):
        node = self.term()
        while self.peek() in '+-':
            op = self.t[self.i]
            self.i += 1
            node = ('bin', op, node, self.term())
        return node

    def term(self):
        node = self.unary()
        while self.peek() in '*/':
            op = self.t[self.i]
            self.i += 1
            node = ('bin', op, node, self.unary())
        return node

    def unary(self):
        if self.peek() == '-':
            self.i += 1
            return ('neg', self.unary())
        return self.atom()

    def atom(self):
        self.skip()
        rest = self.t[self.i:]
        if rest.startswith('('):
            m = CAST_RE.match(rest)
            if m:
                self.i += m.end()
                return self.unary()
            self.i += 1
            node = self.expr()
            self.expect(')')
            return node
        m = re.match(r'^([a-z_][a-z_0-9]*)\s*\(', rest)
        if m:
            self.i += m.end()
            args = []
            if self.peek() == ')':
                self.i += 1
                return ('call', m.group(1), args)
            while True:
                args.append(self.expr())
                if self.peek() == ',':
                    self.i += 1
                    continue
                self.expect(')')
                break
            return ('call', m.group(1), args)
        m = VEC_MEM_RE.match(rest)
        if m:
            self.i += m.end()
            return ('vmem', int(m.group(1)), m.group(2).strip())
        if rest.startswith('MEM['):
            m = MEM_RE.match(rest)
            if m:
                self.i += m.end()
                return ('mem', m.group(1).strip())
            raise ValueError('bad MEM %r' % rest[:60])
        m = re.match(r'^(?:v\d+)\[(.*?)\]', rest)
        if m:
            self.i += m.end()
            return ('rawmem', m.group(1).strip())
        m = NUM_RE.match(rest)
        if m:
            self.i += m.end()
            return ('num', m.group(0))
        m = re.match(r'^[A-Za-z_][\w.$]*', rest)
        if m:
            self.i += m.end()
            return ('name', m.group(0))
        raise ValueError('unparsed %r' % rest[:60])


def parse(text):
    p = Parser(normalize(text))
    node = p.expr()
    p.skip()
    if p.i != len(p.t):
        raise ValueError('trailing %r' % p.t[p.i:])
    return node


# ---------------------------------------------------------------------------------------------
# resolution


class Render:
    """Resolve an SSA expression to a tree whose leaves are `(group, byte offset)`."""

    def __init__(self, fn, bb):
        self.fn = fn
        self.bb = bb
        self.groups = {}     # key -> [offsets]
        self.opaque = 0

    def go(self, node, depth=0):
        if depth > 260 or not isinstance(node, tuple):
            return ('raw', str(node))
        k = node[0]
        if k == 'num':
            c = node[1]
            if c in CONST:
                return ('num', CONST[c])
            try:
                return ('num', pretty(float(c)))
            except ValueError:
                return ('num', c)
        if k in ('mem', 'vmem'):
            inner = node[-1]
            key, off = strip_consts(inner)
            if node[0] == 'vmem':
                key = 'V%d:%s' % (node[1], key)
            self.groups.setdefault(key, []).append(off)
            return ('leaf', key, off)
        if k == 'rawmem':
            self.opaque += 1
            return ('raw', 'v[%s]' % node[1])
        if k == 'name':
            return self.name(node[1], depth + 1)
        if k == 'neg':
            return ('neg', self.go(node[1], depth + 1))
        if k == 'bin':
            return ('bin', node[1], self.go(node[2], depth + 1), self.go(node[3], depth + 1))
        if k == 'call':
            return ('call', node[1], [self.go(a, depth + 1) for a in node[2]])
        return ('raw', str(node))

    def name(self, name, depth):
        got = self.fn.defs.get((self.bb, name))
        if got is None:
            alt = self.fn.by_name.get(name)
            got = alt[1] if alt else None
        if got is None:
            return ('named', name)
        body = got.strip()
        if body.startswith(('__builtin_assume_aligned', 'IFN_', 'BIT_FIELD', 'MEM <',
                            'VEC_PERM', '.REDUC', 'BIT_INSERT')):
            return ('named', name)
        try:
            sub = parse(body)
        except (ValueError, IndexError):
            return ('named', name)
        return self.go(sub, depth)


def pretty(v):
    if v == int(v) and abs(v) < 1e9:
        return '%d' % int(v)
    return '%g' % v


def fmt(tree, bases):
    if not isinstance(tree, tuple):
        return str(tree)
    k = tree[0]
    if k == 'num':
        return tree[1]
    if k == 'raw':
        return '\u2039%s\u203a' % tree[1]
    if k == 'named':
        return '\u27e8%s\u27e9' % tree[1]
    if k == 'leaf':
        key, off = tree[1], tree[2]
        base = bases.get(key, off)
        n = (off - base) // 4
        row, col = divmod(n, W)
        tag = key if len(key) < 14 else key[:11] + '..'
        if row == 0 and col == 0:
            return 'L0'
        if col == 0:
            return 'L%+d*w1' % row
        return 'L%+d*w1%+d' % (row, col)
    if k == 'neg':
        return '(-%s)' % fmt(tree[1], bases)
    if k == 'bin':
        return '(%s %s %s)' % (fmt(tree[2], bases), tree[1], fmt(tree[3], bases))
    if k == 'call':
        return '%s(%s)' % (tree[1], ', '.join(fmt(x, bases) for x in tree[2]))
    return '\u2039%s\u203a' % (tree,)


def resolve(fn, rhs, bb):
    r = Render(fn, bb)
    try:
        tree = r.go(parse(rhs))
    except (ValueError, IndexError) as e:
        return 'UNRESOLVED (%s) %s' % (e, rhs[:110]), {}, r.opaque
    bases = {}
    for key, offs in r.groups.items():
        bases[key] = min(offs)
    return fmt(tree, bases), bases, r.opaque


def main():
    fn = Func()
    args = sys.argv[1:]

    if '--list' in args:
        for bb in fn.order:
            names = []
            for (b2, n2), _ in fn.debug.items():
                if b2 == bb and not n2.startswith(('D#', 'BEGIN')):
                    names.append(n2)
            print('<bb %-4d %s' % (bb, ' '.join(dict.fromkeys(names))))
        return
    if '--raw' in args:
        want = {int(args[i + 1]) for i, a in enumerate(args) if a == '--bb'}
        for bb in fn.order:
            if want and bb not in want:
                continue
            print('===== <bb %d> =====' % bb)
            for lhs, rhs in fn.stmts[bb]:
                print('  ' + (rhs + ';' if lhs == '#flow' else '%s = %s;' % (lhs, rhs)))
        return
    if '--bb' in args:
        want = {int(args[i + 1]) for i, a in enumerate(args) if a == '--bb'}
        for bb in fn.order:
            if bb not in want:
                continue
            print('===== <bb %d> =====' % bb)
            for lhs, rhs in fn.stmts[bb]:
                if lhs == '#flow':
                    print('  ' + rhs)
                    continue
                text, groups, unk = resolve(fn, rhs, bb)
                gs = ','.join('%s@%d' % (k, min(v) // 4) for k, v in groups.items() if isinstance(v, list))
                print('  %-28s = %-70s  [%s]' % (lhs, text, gs))
        return
    if '--sqrf' in args:
        for bb in fn.order:
            for lhs, rhs in fn.stmts[bb]:
                m = re.match(r'^sqrf\s*\((.*)\)$', rhs)
                if m:
                    text, _, _ = resolve(fn, m.group(1), bb)
                    print('<bb %-4d %-12s %s' % (bb, lhs, text))
        return
    want = [args[i + 1] for i, a in enumerate(args) if a == '--tag']
    for bb in fn.order:
        for lhs, rhs in fn.stmts[bb]:
            if lhs == '#flow':
                continue
            for (b2, n2), val in fn.debug.items():
                if b2 == bb and n2 in want and val == lhs:
                    text, groups, _ = resolve(fn, lhs, bb)
                    gs = ','.join('%s@%d' % (k, min(v) // 4) for k, v in groups.items() if isinstance(v, list))
                    print('<bb %-4d %-22s %s   [%s]' % (bb, n2, text, gs))


main()
