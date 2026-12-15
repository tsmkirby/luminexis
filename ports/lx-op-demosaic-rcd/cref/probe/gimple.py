"""Resolve the shipped translation unit's optimized GIMPLE into arithmetic trees over tile taps.

`-O3 -ffast-math` on the shipped translation unit leaves a specific parenthesisation at each
statement, and the port has to write that parenthesisation out. `-fdump-tree-optimized` prints
it; this reads it back.

Naming the leaves is the hard part. gcc hoists pointer arithmetic into induction variables, so a
leaf prints as `MEM[(float *)_1717 + -448B]` where `_1717` is some cursor, not an array base.
This does affine dataflow over the SSA names: every pointer is tracked as `(array, offset)` with
`array` seeded from the dump's own `# DEBUG <source name> => <ssa>` lines (`cfa => _455`,
`lpf => _324`, ...), and every `+ kB` folds into the offset. Within one statement every leaf of
one array shares the same symbolic offset, so subtracting the smallest leaves the tap - which
is printed in the source's own `c[+1*w1-1]` vocabulary.

    python cref/probe/gimple.py --list                  # blocks and the names they define
    python cref/probe/gimple.py --bb 101                # one block, resolved
    python cref/probe/gimple.py --name N_Grad --name V_Est
    python cref/probe/gimple.py --sqrf                  # every sqrf argument
    python cref/probe/gimple.py --raw --bb 144          # the GIMPLE text
"""

import os
import re
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DUMP = os.path.join(CRATE, 'cref', 'probe', 'tu.optimized')
FN = 'rcd_demosaic._omp_fn.0'
W = 112

BB_RE = re.compile(r'^  <bb (\d+)>')
DEF_RE = re.compile(r'^([\w.$]+)\s*=\s*(.+);$')
DEBUG_RE = re.compile(r'^\s+# DEBUG (\w+) => (.+)$')
MEM_RE = re.compile(r"MEM\[\((?:const )?float \*\)(.*?)\]")
TIDY_RE = re.compile(r'^(?:v\d*|m)\[([-+]?\d+)(?:B)?\]$')
NUM_RE = re.compile(r'^-?(?:\d+\.\d*(?:e[-+]\d+)?|\d+(?:e[-+]\d+)?)')
CAST_RE = re.compile(r'^\((?:void|float|const float|unsigned long long|long long unsigned int|'
                     r'sizetype|ssizetype|unsigned int|int) \*?\)\s*')

CONST = {
    '1.00000001335143196001808973960578441619873046875e-10': 'epssq',
    '9.99999974737875163555145263671875e-6': 'eps',
    '5.0000000000000000000000000000000000000000e-1': '0.5',
    '2.5000000000000000000000000000000000000000e-1': '0.25',
}

# The arrays `rcd_demosaic` works in, from the dump's own DEBUG lines.
ARRAYS = ('cfa', 'lpf', 'VH_Dir', 'P_CDiff_Hpf', 'Q_CDiff_Hpf', 'rgb0', 'rgb1', 'rgb2',
          'out', 'in')


def read_function():
    text = open(DUMP, encoding='utf-8', errors='replace').read().splitlines()
    start = next(i for i, l in enumerate(text)
                 if l.startswith(';; Function ') and '(%s,' % FN in l)
    end = next((j for j in range(start + 1, len(text)) if text[j].startswith(';; Function ')),
               len(text))
    blocks, cur = [], None
    for l in text[start + 1:end]:
        m = BB_RE.match(l)
        if m:
            cur = {'id': int(m.group(1)), 'lines': []}
            blocks.append(cur)
        elif cur is not None:
            cur['lines'].append(l)
    return blocks


def all_defs(blocks):
    d = {}
    for b in blocks:
        for l in b['lines']:
            m = DEF_RE.match(l.strip())
            if m:
                d.setdefault(m.group(1), m.group(2).strip())
    return d


def array_seeds(blocks):
    """`NAME => ssa`, and which ssa is which array, from the dump's DEBUG lines."""
    seeds = {}
    for b in blocks:
        for l in b['lines']:
            m = DEBUG_RE.match(l)
            if not m:
                continue
            name, val = m.group(1), m.group(2).strip()
            sm = re.match(r'^(_\d+)$', val)
            if not sm:
                continue
            if name in ('cfa', 'lpf', 'VH_Dir', 'P_CDiff_Hpf', 'Q_CDiff_Hpf', 'out', 'in'):
                seeds[sm.group(1)] = name
            elif name == 'rgb':
                seeds[sm.group(1)] = 'rgb'
    return seeds


# ---------------------------------------------------------------------------------------------
# affine pointers


class Affine:
    """`(array, offset)` where offset is the symbolic tail of a pointer expression."""

    __slots__ = ('array', 'off')

    def __init__(self, array, off):
        self.array = array
        self.off = off

    def plus(self, tail):
        off = tail.strip()
        if not off:
            return Affine(self.array, self.off)
        if not self.off:
            return Affine(self.array, off)
        return Affine(self.array, '%s %s' % (self.off, off if off[0] in '+-' else '+' + off))

    def __repr__(self):
        return 'Affine(%s, %s)' % (self.array, self.off)


def split_mem(inner):
    """`_1717 + -448B` -> ('_1717', '-448')."""
    inner = inner.strip()
    m = re.match(r'^([\w.$]+)\s*([-+]\s*\d+)B\s*$', inner)
    if m:
        return m.group(1), m.group(2).replace(' ', '')
    m = re.match(r'^([\w.$]+)\s*$', inner)
    if m:
        return m.group(1), ''
    # `_1717 + 4B + _2676 * 4` style, or a sum with an ivtmp
    m = re.match(r'^([\w.$]+)\s*(.*)$', inner)
    if m:
        tail = m.group(2).replace(' ', '')
        tail = re.sub(r'([-+])', r' \1', tail)
        # a trailing `+ -448B` stays symbolic; fine for our purposes
        return m.group(1), tail.strip()
    return inner, ''


class Resolver:
    def __init__(self, defs, seeds):
        self.defs = defs
        self.seeds = seeds
        self.cache = {}

    def ptr(self, name, depth=0):
        """Affine value of an SSA pointer name, or None."""
        if name in self.cache:
            return self.cache[name]
        if name in self.seeds:
            v = Affine(self.seeds[name], '')
            self.cache[name] = v
            return v
        if depth > 40:
            return None
        self.cache[name] = None
        body = self.defs.get(name)
        if body is None:
            return None
        body = body.strip()
        m = re.match(r'^__builtin_assume_aligned \((.+), \d+\)$', body)
        if m:
            v = self.ptr(m.group(1).strip(), depth + 1)
            self.cache[name] = v
            return v
        body = CAST_RE.sub('', body).strip()
        if body.startswith('MEM['):
            return None
        if '*' in body and '+' not in body and '-' not in body:
            return None
        m = re.match(r'^([\w.$]+)\s*([-+]\s*.+)$', body)
        if m:
            base = self.ptr(m.group(1), depth + 1)
            if base is None:
                return None
            tail = m.group(2).replace(' ', '')
            v = base.plus(re.sub(r'^([-+])', r'\1', tail))
            self.cache[name] = v
            return v
        m = re.match(r'^([-+]?\d+)\s*\+\s*([\w.$]+)$', body)
        if m:
            base = self.ptr(m.group(2), depth + 1)
            if base is None:
                return None
            v = base.plus(m.group(1))
            self.cache[name] = v
            return v
        m = re.match(r'^([\w.$]+)$', body)
        if m:
            v = self.ptr(m.group(1), depth + 1)
            self.cache[name] = v
            return v
        return None


# ---------------------------------------------------------------------------------------------
# expression parse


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
            # a cast, or a parenthesised expression
            m = CAST_RE.match(rest)
            if m:
                self.i += m.end()
                return self.unary()
            self.i += 1
            node = self.expr()
            self.expect(')')
            return node
        m = re.match(r'^(sqrf|interpolatef|fmaxf|fabsf)\s*\(', rest)
        if m:
            self.i += m.end()
            args = []
            while True:
                args.append(self.expr())
                if self.peek() == ',':
                    self.i += 1
                    continue
                self.expect(')')
                break
            return ('call', m.group(1), args)
        if rest.startswith('MEM['):
            m = MEM_RE.match(rest)
            if m:
                self.i += m.end()
                return ('memraw', m.group(1).strip(), rest[:m.end()])
            raise ValueError('bad MEM %r' % rest[:60])
        m = re.match(r'^(?:v\d*|m)\[([-+]?\d+)(?:B)?\]', rest)
        if m:
            self.i += m.end()
            return ('memraw', '#%sB' % m.group(1), m.group(0))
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
    p = Parser(text.strip())
    node = p.expr()
    p.skip()
    if p.i != len(p.t):
        raise ValueError('trailing %r' % p.t[p.i:])
    return node


def byte_of(tail):
    m = re.search(r'([-+]\s*\d+)B\s*$', tail)
    return int(m.group(1).replace(' ', '')) if m else 0


class Tree:
    """Resolve an expression to a tree with leaves labelled by (array, byte offset)."""

    def __init__(self, defs, res):
        self.defs = defs
        self.res = res
        self.groups = {}

    def go(self, node, depth=0):
        if depth > 200:
            return ('raw', 'DEEP')
        if not isinstance(node, tuple):
            return ('raw', str(node))
        k = node[0]
        if k == 'num':
            c = node[1]
            if c in CONST:
                return ('num', CONST[c])
            try:
                return ('num', '%g' % float(c))
            except ValueError:
                return ('num', c)
        if k == 'memraw':
            base, tail = split_mem(node[1].lstrip('#'))
            aff = self.res.ptr(base)
            if aff is None:
                return ('raw', 'MEM[%s]' % node[1])
            off = byte_of(aff.off) + byte_of(tail)
            self.groups.setdefault(aff.array, []).append(off)
            return ('leaf', aff.array, off)
        if k == 'name':
            body = self.defs.get(node[1])
            if body is None:
                return ('name', node[1])
            body = body.strip()
            m = re.match(r'^(ABS_EXPR|MAX_EXPR|MIN_EXPR)\s*<(.+)>$', body)
            if m:
                return ('call', m.group(1).split('_')[0].lower(),
                        [self.go(parse(m.group(2)), depth + 1)])
            if body.startswith('.REDUC_PLUS'):
                inner = re.match(r'^\.REDUC_PLUS \((.+)\)$', body)
                if inner:
                    return ('reduc', self.go(parse(inner.group(1)), depth + 1))
                return ('raw', body)
            if body.startswith('__builtin_assume_aligned'):
                return ('raw', node[1])
            try:
                sub = parse(body)
            except (ValueError, IndexError):
                return ('raw', node[1])
            return self.go(sub, depth + 1)
        if k == 'neg':
            return ('neg', self.go(node[1], depth + 1))
        if k == 'bin':
            return ('bin', node[1], self.go(node[2], depth + 1), self.go(node[3], depth + 1))
        if k == 'call':
            return ('call', node[1], [self.go(a, depth + 1) for a in node[2]])
        return ('raw', str(node))


def fmt(tree, bases):
    if not isinstance(tree, tuple):
        return str(tree)
    k = tree[0]
    if k == 'num':
        return tree[1]
    if k == 'name':
        return '\u27e8%s\u27e9' % tree[1]
    if k == 'raw':
        return '\u2039%s\u203a' % tree[1]
    if k == 'leaf':
        arr, off = tree[1], tree[2]
        base = bases.get(arr, off)
        k2 = (off - base) // 4
        row, col = divmod(k2, W)
        if arr in ('VH_Dir', 'cfa'):
            if row == 0 and col == 0:
                return 'c[0]'
            return 'c[%s]' % ('%d*w1' % row if not col else '%d*w1%+d' % (row, col))
        # a half-density plane, and the rgb planes, index as `[+N]` from the group's lowest
        tag = '' if arr == 'cfa' else arr
        return '%s[%+d]' % (tag or '?', k2) if row == 0 and col == 0 else '%s[%d..]' % (
            tag or '?', k2)
    if k == 'neg':
        return '(-%s)' % fmt(tree[1], bases)
    if k == 'bin':
        return '(%s %s %s)' % (fmt(tree[2], bases), tree[1], fmt(tree[3], bases))
    if k == 'call':
        return '%s(%s)' % (tree[1], ', '.join(fmt(x, bases) for x in tree[2]))
    if k == 'reduc':
        return 'reduc(%s)' % fmt(tree[1], bases)
    return str(tree)


def resolve_text(text, defs, res):
    t = Tree(defs, res)
    try:
        tree = t.go(parse(text))
    except (ValueError, IndexError) as e:
        return 'UNRESOLVED (%s) %s' % (e, text[:110])
    bases = {}
    for arr, offs in t.groups.items():
        bases[arr] = min(offs)
    return fmt(tree, bases)


def main():
    blocks = read_function()
    defs = all_defs(blocks)
    res = Resolver(defs, array_seeds(blocks))
    args = sys.argv[1:]
    raw = '--raw' in args

    def one(text):
        return text if raw else resolve_text(text, defs, res)

    if '--list' in args:
        for b in blocks:
            names = [m.group(1) for m in (DEBUG_RE.match(l) for l in b['lines']) if m]
            if names:
                print('<bb %-4d %s>' % (b['id'], ' '.join(dict.fromkeys(names))))
        return
    if '--sqrf' in args:
        for b in blocks:
            for l in b['lines']:
                m = re.match(r'^(\S+) = sqrf \((_\d+)\);$', l.strip())
                if m:
                    print('<bb %-4d %-10s %s' % (b['id'], m.group(1), one(m.group(1))))
        return
    if '--bb' in args:
        want = {int(args[i + 1]) for i, a in enumerate(args) if a == '--bb'}
        for b in blocks:
            if b['id'] not in want:
                continue
            print('===== <bb %d> =====' % b['id'])
            for l in b['lines']:
                m = DEBUG_RE.match(l)
                if m:
                    print('# %-24s %s' % (m.group(1), one(m.group(2).strip())))
                    continue
                s = l.strip()
                if not s or s.startswith('#'):
                    continue
                m = DEF_RE.match(s)
                if m:
                    print('%-30s = %s' % (m.group(1), one(m.group(2))))
                elif s.startswith(('if', 'goto', 'return')):
                    print(s)
        return
    want = [args[i + 1] for i, a in enumerate(args) if a == '--name']
    for b in blocks:
        for l in b['lines']:
            m = DEBUG_RE.match(l)
            if m and (not want or m.group(1) in want):
                print('<bb %-4d %-24s %s' % (b['id'], m.group(1), one(m.group(2).strip())))


main()
