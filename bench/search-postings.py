#!/usr/bin/env python3
"""Compare only the postings for two local indexes, never use real history."""
from contextlib import closing
from pathlib import Path
import random
import sqlite3
import struct
import tempfile


def measure(path, varied):
    rng = random.Random(42)
    with closing(sqlite3.connect(path)) as db:
        db.executescript("""
            CREATE TABLE grams(gram TEXT NOT NULL,at REAL NOT NULL, id INTEGER NOT NULL,
                PRIMARY KEY(gram,at DESC,id DESC)) WITHOUT ROWID;
            CREATE INDEX grams_message ON grams(id);
            CREATE VIRTUAL TABLE f USING fts5(pairs, content='', detail=none,
                columnsize=0, tokenize='ascii');
            INSERT INTO f(f,rank) VALUES('secure-delete',1);
            CREATE TABLE f_order(slot INTEGER PRIMARY KEY, at REAL NOT NULL,
                parent INTEGER NOT NULL, id INTEGER NOT NULL UNIQUE, UNIQUE(at,parent,id));
        """)
        for i in range(5000):
            body = ('Боты для поиска. Public message ' + str(i) + ' on host example.' +
                    ' Check the installation for Windows and Linux after the update of desktop services, test CI output for the new version. ' * 4)
            if varied:
                body = body[:128] + ''.join(rng.choices('abcdef0123456789 /.-', k=384))
            # This fixture uses only letters with a simple uppercase mapping.
            # Production uses the regex engine's simple Unicode case folding.
            text = body.upper()
            pairs = sorted(set(a+b for a, b in zip(text, text[1:])))
            # The last insert is backdated. Insertion order cannot be used
            # as a substitute for event time across independent transcripts.
            at = 1700000000.1 + (i if i != 4999 else -1)
            db.executemany("INSERT INTO grams VALUES(?,?,?)",
                           ((pair, at, i + 1) for pair in pairs))
            encoded = ' '.join(pair.encode().hex() for pair in pairs)
            # Timestamps in this fixture are unique. Rust also handles ties
            # and saturated gaps with the same logical cursor.
            slot = struct.unpack('>q', struct.pack('>d', at))[0]
            db.execute("INSERT INTO f_order VALUES(?,?,?,?)", (slot, at, i + 1, i + 1))
            db.execute("INSERT INTO f(rowid,pairs) VALUES(?,?)", (slot, encoded))
            if i % 64 == 0:
                db.commit()
        db.commit()
        sizes = dict(db.execute("SELECT name,pgsize FROM dbstat WHERE aggregate=1"))
        first = db.execute("SELECT id FROM grams WHERE gram=? ORDER BY at DESC,id DESC LIMIT 1",
                           ('БО',)).fetchone()
        last = db.execute("SELECT o.id FROM f(?) x CROSS JOIN f_order o ON o.slot=x.rowid "
                          "ORDER BY x.rowid DESC LIMIT 1",
                          ('БО'.encode().hex(),)).fetchone()
        assert first == last == (4999,)
        print('varied' if varied else 'repeated', 'B-tree bytes', sizes['grams'] + sizes['grams_message'],
              'FTS5 including order bytes', sum(size for name, size in sizes.items()
                                               if name.startswith(('f_', 'sqlite_autoindex_f_order_'))),
              'newest by time', first[0], 'newest by slot', last[0])


if __name__ == '__main__':
    print('SQLite', sqlite3.sqlite_version)
    with tempfile.TemporaryDirectory() as root:
        for varied in (False, True):
            measure(Path(root) / str(varied), varied)
