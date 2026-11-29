"""Xtools: the control page and its API, plus the scheduler. Standard library only."""
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from xt import browser, clock, db, engine, env, human, i18n, playbook, scheduler, stats  # noqa: E402
from xt.i18n import msg, tr  # noqa: E402

WEB = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'web')
LANGS = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'i18n')


def background(name, fn, *args):
    threading.Thread(target=scheduler.run_job, args=(name, fn) + args, daemon=True).start()
    return {'ok': True, 'started': tr(name)}


JOBS = {
    'plan': ('写今天的原创', engine.plan_day),
    'radar': ('领域雷达', engine.radar),
    'frontrow': ('起草前排回复', engine.frontrow),
    'mentions': ('看读者通知', engine.mentions),
    'quotes': ('起草引用', engine.quotes),
    'follows': ('找要关注的人', engine.discover_follows),
    'session': ('互动会话', engine.session),
    'publish': ('到点发原创', engine.publish_due),
    'measure': ('记录数据', engine.measure),
    'learn': ('周报', engine.weekly_learn),
}


# Jobs that open X. Started by hand (the page, an AI's call) they wait for a stop to end and
# keep apart from the last time X was opened: pressing "run" again and again is not a person.
ON_X = {'radar', 'mentions', 'session', 'measure'}
X_SPACING = 10 * 60


def _x_refusal():
    why = engine.halted()
    if why:
        return tr('已停下,不上 X:{why}', why=i18n.render(why))
    wait = X_SPACING - (time.time() - (db.kv_get('last_x_visit') or 0))
    if wait > 0:
        return tr('刚上过 X,{n} 分钟后再试', n=max(1, round(wait / 60)))
    return None


def _post_view(r):
    r = dict(r)
    r['parts'] = json.loads(r['parts'] or '[]')
    r['due'] = clock.fmt(r['due_at']) if r.get('due_at') else None
    return r


def _running():
    job = scheduler.running()
    return {**job, 'job': tr(job['job']) if job['job'] else None}


def state():
    book = db.playbook()
    start = db.today_start()
    snaps = db.q('SELECT at, followers FROM snapshots ORDER BY at DESC LIMIT 30')[::-1]
    plan = human.visits()
    return {
        'setup': bool(book.get('pillars')),
        'about_draft': db.kv_get('about_draft') or {},
        'handle': (book.get('learned') or {}).get('handle'),
        'profile_bound': bool(env.browser_profile()),
        # An identity an AI client browses with ("mcp-..."): X then sees that client's
        # browsing as the account's too. The account is better off with one of its own.
        'profile_shared': (env.browser_profile() or '').startswith('mcp-'),
        'slow': _slow_view(),
        'in_nissewyn': env.in_nissewyn(),
        'browser': browser.reachable(),
        'halted': i18n.render(engine.halted()) if engine.halted() else None,
        'running': _running(),
        'awake': clock.audience_awake(),
        'automation': {k: env.automation(k) for k in ('posts', 'mentions', 'replies', 'quotes', 'likes', 'follows')},
        'today': {
            'posts': [_post_view(r) for r in db.q("SELECT * FROM posts WHERE (due_at>=? OR status='draft' OR published_at>=?) "
                                                  "ORDER BY COALESCE(due_at, created_at)", (start, start))],
            'done': {k: db.count_today('actions', 'kind', k, done=('done',)) for k in engine.KINDS},
            'left': {k: engine.cap_left(k) for k in ('post',) + engine.KINDS},
            # The day's visits to X, on this computer's clock (they follow the owner's day).
            'visits': [{'at': clock.fmt_here(v['at']), 'kind': v['kind'], 'minutes': round(v['minutes']),
                        'done': v['at'] in plan['done']} for v in plan['items']],
            'owner_hours': env.setting('owner.active_hours'),
        },
        'queue': {s: db.one('SELECT COUNT(*) n FROM actions WHERE status=?', (s,))['n'] for s in ('pending', 'queued')},
        'followers': snaps,
        'log': db.logs(40),
        'timezones': env.setting('audience.timezones'),
        'warmup': _warmup_view(book),
        'status': _status(book),
    }


def _status(book):
    """Is it running, in one line: state (on / working / waiting / off / problem), what, next."""
    now, beat, job = time.time(), scheduler.heartbeat(), scheduler.running()
    nxt = []
    p = db.one("SELECT due_at FROM posts WHERE status='scheduled' ORDER BY due_at LIMIT 1")
    if p:
        nxt.append((p['due_at'], '发原创'))
    v = human.next_visit()
    if v:
        nxt.append((v['at'], '逛一会儿 X' if v['kind'] == 'session' else '看一眼 X'))
    nxt.sort()
    nxt = '%s %s' % (clock.fmt_here(nxt[0][0]), tr(nxt[0][1])) if nxt else ''
    def out(state, text, detail='', **values):
        return {'state': state, 'text': tr(text, **values), 'detail': i18n.render(detail) if detail else '', 'next': nxt,
                'beat': beat['at'], 'job': tr(job['job']) if job['job'] else None, 'since': job['since']}
    if os.environ.get('XTOOLS_NO_SCHEDULER'):
        return out('off', '没有在运行', msg('自动调度被关掉了(XTOOLS_NO_SCHEDULER),只能手动操作'))
    if job['job']:
        return out('working', '运行中 · 正在{job}', msg('已经 {n} 秒', n=int(now - job['since'])), job=job['job'])
    if not book.get('pillars'):
        if not env.browser_profile():
            return out('problem', '已启动 · 还没指定 X 账号', msg('到 Nissewyn › 插件 › Xtools › 设置,选登录了你 X 的浏览器身份'))
        return out('waiting', '已启动 · 等你完成下面的「开始」', msg('填好你是谁、想吸引谁、目标,它读完账号后自动开始运营'))
    if env.setting('paused'):
        return out('off', '已暂停', msg('在 Nissewyn › 插件 › Xtools › 设置 里关掉「全部暂停」就继续'))
    h = engine.halted()
    if h:
        return out('problem', '已停下', h)
    if not beat['at'] or now - beat['at'] > 180:
        return out('problem', '调度没有在跑', msg('超过 3 分钟没有动静;到 Nissewyn 里把 Xtools 关掉再打开'))
    if beat['idle'] == 'no_browser':
        return out('problem', '等浏览器', msg('Unzoo 浏览器没有响应,连上后自动继续'))
    if beat['idle'] == 'error':
        return out('problem', '运行中 · 上一轮出错', msg('看下面「最近」里的记录'))
    if beat['idle'] == 'asleep':
        return out('on', '运行中 · 不在你上 X 的时段', msg('这段时间不刷 X、不互动,只按时发排好的原创'))
    return out('on', '运行中 · 等下一次上 X', msg('每天上 X 的次数、时间和时长都不一样'))


def _slow_view():
    s = human.slowdown()
    return {'pct': int(s['factor'] * 100), 'until': clock.fmt_here(s['until'])} if s else None


def _warmup_view(book):
    w = engine.warmup()
    if not w:
        return None
    prof = (book.get('learned') or {}).get('profile') or {}
    todo = []
    if prof.get('default_avatar'):
        todo.append(tr('换一张真实的头像'))
    if prof.get('banner') is False:
        todo.append(tr('加一张横幅图'))
    if not (prof.get('bio') or '').strip():
        todo.append(tr('写一句简介:你是谁、关注你能看到什么'))
    # The person's own clock, not the readers' zone: "11-24 07:49" in UTC-8 read as
    # this morning on a UTC+9 computer, while the switch was still hours away.
    return {**w, 'name': tr(w['name']), 'what': tr(w['what']), 'next': clock.fmt_here(w['next_at']), 'end': clock.fmt_here(w['end_at']), 'todo': todo,
            'mode': env.setting('warmup.mode'), 'new_account': engine.is_new_account(book)}


def handle_get(path, qs):
    one = lambda k, d=None: (qs.get(k) or [d])[0]
    if path == '/api/ping':
        return {'ok': True, 'app': 'xtools'}
    if path == '/api/state':
        return state()
    if path == '/api/playbook':
        book = db.playbook()
        for report in book.get('history') or []:       # the weekly changes, in the reader's language
            report['changes'] = [i18n.render(c) for c in report.get('changes') or []]
        return book
    if path == '/api/stats':
        return stats.stats(max(1, min(90, int(one('days', 30)))))
    if path == '/api/posts':
        st = one('status')
        rows = db.q('SELECT * FROM posts WHERE status=? ORDER BY id DESC LIMIT 100', (st,)) if st else \
            db.q('SELECT * FROM posts ORDER BY id DESC LIMIT 100')
        return {'items': [_post_view(r) for r in rows]}
    if path == '/api/actions':
        st = one('status', 'pending')
        return {'items': db.q('SELECT * FROM actions WHERE status=? ORDER BY id DESC LIMIT 200', (st,))}
    if path == '/api/seen':
        return {'items': db.q('SELECT * FROM seen ORDER BY captured_at DESC LIMIT 150')}
    if path == '/api/log':
        return {'items': db.logs(300)}
    return None


def handle_post(path, body):
    if path == '/api/about/save':
        d = db.kv_get('about_draft') or {}
        d.update({k: (body.get(k) or '') for k in ('who', 'audience', 'goal', 'site') if k in body})
        db.kv_set('about_draft', d)
        return {'ok': True}
    if path == '/api/about/draft':
        src = 'site' if body.get('source') == 'site' else 'account'
        url = (body.get('url') or '').strip()
        if src == 'site' and not url:
            return {'ok': False, 'error': tr('先填网站地址')}
        return background('读网站、填写基本信息' if src == 'site' else '读 X 账号、填写基本信息', playbook.draft_about, src, url)
    if path == '/api/setup':
        about = {k: (body.get(k) or '').strip() for k in ('who', 'audience', 'goal', 'site')}
        d = db.kv_get('about_draft') or {}
        d.update(about)
        db.kv_set('about_draft', d)
        return background('读账号、生成打法', playbook.setup, about)
    if path == '/api/playbook':
        book = db.playbook()
        for k in ('positioning', 'voice', 'pillars', 'keywords', 'watch', 'language', 'about'):
            if k in body:
                book[k] = body[k]
        db.save_playbook(book)
        return {'ok': True}
    if path == '/api/run':
        job = JOBS.get(body.get('job'))
        if not job:
            return {'ok': False, 'error': 'unknown job'}
        if body.get('job') in ON_X:
            refused = _x_refusal()
            if refused:
                return {'ok': False, 'error': refused}
            db.kv_set('last_x_visit', time.time())
        return background(*job)
    if path == '/api/posts/publish':
        return background('发一条原创', engine.publish_due, int(body['id']))
    if path == '/api/warmup':
        if body.get('action') == 'end':
            db.kv_set('warmup_ended', True)
            db.log(msg('养号期提前结束'))
        elif body.get('action') == 'restart':
            db.kv_set('warmup_ended', None)
            db.kv_set('warmup_start', time.time())
            db.log(msg('养号期从今天重新开始'))
        return {'ok': True}
    if path == '/api/resume':
        db.kv_set('halt', None)
        db.log(msg('已恢复自动运行'))
        return {'ok': True}
    if path == '/api/posts/write':
        def write():
            book = db.playbook()
            pillar = next((p for p in book.get('pillars', []) if p['name'] == body.get('pillar')), None)
            pid = engine.add_post(engine.write_post(pillar, body.get('format'), body.get('extra', '')))
            db.log(msg('写好一条草稿 #{id}', id=pid))
        return background('写一条原创', write)
    if path == '/api/posts/save':
        db.run('UPDATE posts SET parts=? WHERE id=?', (json.dumps(body['parts'], ensure_ascii=False), body['id']))
        return {'ok': True}
    if path == '/api/posts/schedule':
        due = body.get('due_at') or time.time() + 60
        db.run("UPDATE posts SET status='scheduled', due_at=? WHERE id=? AND status IN ('draft','failed','scheduled')", (due, body['id']))
        return {'ok': True}
    if path == '/api/posts/unschedule':
        db.run("UPDATE posts SET status='draft' WHERE id=? AND status='scheduled'", (body['id'],))
        return {'ok': True}
    if path == '/api/posts/delete':
        db.run("DELETE FROM posts WHERE id=? AND status!='published'", (body['id'],))
        return {'ok': True}
    if path == '/api/actions/approve':
        for i in body.get('ids') or []:
            db.run("UPDATE actions SET status='queued', due_at=? WHERE id=? AND status='pending'", (time.time(), i))
        return {'ok': True}
    if path == '/api/actions/reject':
        for i in body.get('ids') or []:
            db.run("UPDATE actions SET status='rejected' WHERE id=? AND status IN ('pending','queued')", (i,))
        return {'ok': True}
    if path == '/api/actions/edit':
        db.run("UPDATE actions SET text=? WHERE id=? AND status IN ('pending','queued')", (body.get('text', ''), body['id']))
        return {'ok': True}
    return None


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def _send(self, code, data, ctype='application/json; charset=utf-8'):
        raw = data if isinstance(data, bytes) else json.dumps(data, ensure_ascii=False, default=str).encode('utf-8')
        self.send_response(code)
        self.send_header('Content-Type', ctype)
        self.send_header('Content-Length', str(len(raw)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(raw)

    def _lang(self, u):
        """The page asks for its language with X-Lang (or ?lang=); without one, the default."""
        i18n.use(self.headers.get('X-Lang') or (parse_qs(u.query).get('lang') or [None])[0])

    def do_GET(self):
        u = urlparse(self.path)
        self._lang(u)
        if u.path.startswith('/i18n/'):
            f = os.path.normpath(os.path.join(LANGS, u.path[len('/i18n/'):]))
            if not f.startswith(LANGS) or not os.path.isfile(f):
                return self._send(404, {'error': 'not found'})
            with open(f, 'rb') as fh:
                return self._send(200, fh.read())
        if u.path.startswith('/api/'):
            try:
                out = handle_get(u.path, parse_qs(u.query))
            except Exception as e:
                return self._send(500, {'ok': False, 'error': i18n.render(i18n.of(e))})
            return self._send(200 if out is not None else 404, out if out is not None else {'error': 'not found'})
        name = 'index.html' if u.path in ('/', '') else u.path.lstrip('/')
        f = os.path.normpath(os.path.join(WEB, name))
        if not f.startswith(WEB) or not os.path.isfile(f):
            return self._send(404, {'error': 'not found'})
        ctype = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8',
                 '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml'}.get(os.path.splitext(f)[1], 'application/octet-stream')
        with open(f, 'rb') as fh:
            self._send(200, fh.read(), ctype)

    def do_POST(self):
        u = urlparse(self.path)
        self._lang(u)
        n = int(self.headers.get('Content-Length') or 0)
        try:
            body = json.loads(self.rfile.read(n) or b'{}') if n else {}
            out = handle_post(u.path, body)
        except Exception as e:
            return self._send(500, {'ok': False, 'error': i18n.render(i18n.of(e))})
        self._send(200 if out is not None else 404, out if out is not None else {'error': 'not found'})


def main():
    db.conn()
    if not os.environ.get('XTOOLS_NO_SCHEDULER'):
        scheduler.start()
    srv = ThreadingHTTPServer(('127.0.0.1', env.port()), H)
    print('Xtools on http://127.0.0.1:%d/' % env.port(), flush=True)
    try:
        srv.serve_forever()
    finally:
        browser.close()


if __name__ == '__main__':
    main()
