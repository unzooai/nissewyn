"""The daily work: plan and write posts, watch the niche, draft replies and quotes,
answer mentions, act in sessions, measure, learn. Each job is safe to run again."""
import json
import random
import re
import time

from . import browser, clock, db, env, human, playbook, writer, x
from .i18n import dump, load, msg, of

KINDS = ('reply', 'quote', 'like', 'follow')
KIND_NAMES = {'reply': msg('回复'), 'quote': msg('引用'), 'like': msg('点赞'), 'follow': msg('关注')}


# ---- safety ------------------------------------------------------------------

def halted():
    """Why automation is stopped, or None."""
    if env.setting('paused'):
        return msg('已在设置里暂停')
    h = db.kv_get('halt')
    if h and h.get('until', 0) > time.time() and h.get('profile', env.browser_profile()) == env.browser_profile():
        return load(h.get('why'))
    return None


def halt(why, minutes):
    db.kv_set('halt', {'why': dump(why), 'until': time.time() + minutes * 60, 'at': time.time(), 'profile': env.browser_profile()})
    db.log(msg('停下 {minutes} 分钟:{why}', minutes=minutes, why=why), 'warn')


x.GATE['why'] = halted


def on_unhealthy(state):
    if state == 'limited':
        return _limited()
    if state == 'error':
        return obstacle(msg('X 页面出错'))
    if state == 'flagged':
        # X thinks this looks automated or suspicious: the strongest warning short of a lock.
        db.kv_set('limit_strikes', (db.kv_get('limit_strikes') or []) + [time.time()])
        db.kv_set('slow', {'factor': 0.3, 'until': time.time() + 10 * 86400, 'at': time.time()})
        return halt(msg('X 提示操作像自动化或有可疑活动:停 3 天,之后一周只做平时的 30%;请先到浏览器里看看账号'), 3 * 24 * 60)
    minutes = {'locked': 60 * 24 * 7, 'signed_out': 60 * 24}.get(state, 60)
    why = {'locked': msg('X 账号被锁或需要验证,请到浏览器里处理'),
           'signed_out': browser.signed_out_text()}.get(state, state)
    halt(why, minutes)


def obstacle(why, now=None):
    """Something stood in the way -- an action that did not go through, a page that did not
    come, the browser failing: stop at once, and do not try again soon. A wall pushed against
    again and again is what gets an account banned.
      first time in a day   2 hours
      again within the day  the rest of the owner's day (at least 3 hours)"""
    now = time.time() if now is None else now
    hits = [t for t in db.kv_get('obstacles') or [] if now - t < 86400] + [now]
    db.kv_set('obstacles', hits)
    if len(hits) == 1:
        minutes = 120
    else:
        start = human.owner_window(now)[0]
        until = start if start > now else human.owner_window(now + 86400)[0]
        minutes = max(180, round((max(until, now + 3 * 3600) - now) / 60))
    halt(msg('遇到阻碍,立即停下:{why}', why=why), minutes)


def after_failure(what, error):
    """An action did not go through: what X shows decides how long to stop; any failure stops."""
    try:
        state = x.health()
    except browser.BrowserError:
        state = 'ok'
    if state != 'ok':
        return on_unhealthy(state)
    obstacle(msg('{what}没做成({error})', what=what, error=error or '?'))


def _limited(now=None):
    """X said too much, too fast. A person told that stops for the day; told again within the
    week, they use X less for days, not the same as before the moment the pause is over:
      first time in a week   no more X today (until the owner's next day, at least 3 hours)
      second time            the same, then 3 days at half of everything
      third time and on      2 days off, then a week at under a third"""
    now = time.time() if now is None else now
    strikes = [t for t in db.kv_get('limit_strikes') or [] if now - t < 7 * 86400] + [now]
    db.kv_set('limit_strikes', strikes)
    start = human.owner_window(now)[0]
    until = start if start > now else human.owner_window(now + 86400)[0]
    until = max(until, now + 3 * 3600)
    n = len(strikes)
    if n == 1:
        why = msg('X 提示操作太频繁(限流):今天不再上 X')
    else:
        if n >= 3:
            until = max(until, now + 2 * 86400)
        factor, days = (0.5, 3) if n == 2 else (0.3, 7)
        db.kv_set('slow', {'factor': factor, 'until': until + days * 86400, 'at': now})
        why = msg('X 一周内第 {n} 次提示操作太频繁(限流):先停到 {until},之后 {days} 天只做平时的 {pct}%',
                  n=n, until=clock.fmt_here(until), days=days, pct=int(factor * 100))
    halt(why, max(1, round((until - now) / 60)))


# ---- warm-up (养号期) ------------------------------------------------------------
# A new or small account that suddenly posts, replies and follows every day looks like a
# bot to X. So it starts the way a person new to X does, in three stages:
#   1 只逛  look around: read the timeline and the niche, like a few posts, answer anyone
#           who talks to it; no originals, no replies to strangers, no follows, no quotes
#   2 开口  start talking: one original a day, a few replies under peers' posts, a few follows
#   3 起步  everything, the daily caps rising day by day to the full amount
# Stage 1 takes the first fifth of the period, stage 2 runs to half of it.

STAGES = {
    1: ('只逛', '只看时间线和领域里的帖、少量点赞、回应找你的人;不发原创、不在别人帖下回复、不关注、不引用'),
    2: ('开口', '每天最多 1 条原创,少量前排回复和关注;不引用'),
    3: ('起步', '什么都做,每天的上限逐天放开到设定值'),
}
NEW_FOLLOWERS, NEW_DAYS = 500, 180


def is_new_account(book=None):
    """Fewer than 500 followers, or joined X under half a year ago (unknown counts as new)."""
    prof = ((book or db.playbook()).get('learned') or {}).get('profile') or {}
    followers, joined = prof.get('followers'), prof.get('joined_at')
    return followers is None or followers < NEW_FOLLOWERS or bool(joined and time.time() - joined < NEW_DAYS * 86400)


def warmup():
    """Where the account is in its warm-up, or None when it is not in one."""
    book = db.playbook()
    mode, total = env.setting('warmup.mode') or 'auto', env.setting('warmup.days') or 0
    if not book.get('pillars') or mode == 'off' or total <= 0 or db.kv_get('warmup_ended'):
        return None
    if mode == 'auto' and not is_new_account(book):
        return None
    start = db.kv_get('warmup_start')
    if start is None:
        start = time.time()
        db.kv_set('warmup_start', start)
    day = (time.time() - start) / 86400
    if day >= total:
        return None
    s1 = max(1, round(total * 0.2))
    s2 = max(s1 + 1, round(total * 0.5))
    stage = 1 if day < s1 else 2 if day < s2 else 3
    ends = {1: s1, 2: min(s2, total), 3: total}[stage]
    return {'stage': stage, 'name': STAGES[stage][0], 'what': STAGES[stage][1], 'day': int(day) + 1, 'days': total,
            'next_at': start + ends * 86400, 'end_at': start + total * 86400,
            'progress': 0 if stage < 3 else (day - s2) / max(1, total - s2)}


def stage():
    w = warmup()
    return w['stage'] if w else None


def _warm_cap(kind, cap):
    w = warmup()
    if not w:
        return cap
    r = env.setting('warmup.ratio')
    r = 0.4 if r is None else (r / 100 if r > 1 else r)    # a percentage; old values were 0-1
    if w['stage'] == 1:
        f = {'post': 0, 'reply': r * 0.25, 'quote': 0, 'like': r * 0.5, 'follow': 0}[kind]
    elif w['stage'] == 2:
        if kind == 'post':
            return min(1, cap)
        f = {'reply': r, 'quote': 0, 'like': r, 'follow': r * 0.5}[kind]
    else:
        f = r + (1 - r) * w['progress']
    return int(cap * f + (0.5 if f else 0)) if cap else 0


def cap_left(kind):
    """How many more of this kind today, after warm-up, today's count and the hourly limit."""
    cap = _warm_cap(kind, env.setting('caps.' + kind) or 0)
    f = human.slow_factor()
    if f < 1:
        cap = int(cap * f)
    if kind == 'post':
        done = db.count_today('posts', 'kind', 'post', done=('published',))
    else:
        done = db.count_today('actions', 'kind', kind, done=('done',))
    hour = db.one("SELECT (SELECT COUNT(*) FROM actions WHERE status='done' AND done_at>?) + "
                  "(SELECT COUNT(*) FROM posts WHERE status='published' AND published_at>?) n",
                  (time.time() - 3600, time.time() - 3600))['n']
    return max(0, min(cap - done, (env.setting('caps.per_hour') or 15) - hour))


def gap():
    human.sleep(human.gap())


def _redline_hit(text):
    """A cheap first check; the writer is also told the red lines."""
    low = (text or '').lower()
    words = []
    for r in env.setting('redlines') or []:
        words += [w.strip().lower() for w in re.split(r'[、,，/;；\s]+', r) if len(w.strip()) >= 2]
    return next((w for w in words if w in low), None)


# ---- writing -----------------------------------------------------------------

def _book():
    book = db.playbook()
    if not book.get('pillars'):
        raise RuntimeError(msg('还没有打法:先在 Xtools 页面完成「开始」'))
    return book


def _lang_hint(book):
    lang = env.setting('posts.language')
    if lang in (None, '', 'auto'):
        lang = book.get('language') or 'zh'
    return {'zh': '用中文写。', 'en': 'Write in English.', 'both': '用账号最常用的语言写。'}.get(lang, '用账号最常用的语言写。')


def _fresh_material(pillar, n=6):
    """Recent posts in the niche that relate to this pillar, as raw material."""
    rows = db.q("SELECT handle, text, views, likes FROM seen WHERE captured_at>? AND text!='' "
                "ORDER BY (likes + 3*replies + 4*reposts) DESC LIMIT 60", (time.time() - 36 * 3600,))
    words = set(re.findall(r'\w{2,}', (pillar.get('name', '') + ' ' + pillar.get('what', '')).lower()))
    rows.sort(key=lambda r: -len(words & set(re.findall(r'\w{2,}', r['text'].lower()))))
    return rows[:n]


def write_post(pillar=None, fmt=None, extra=''):
    """One original post (or thread) for a pillar, in the account's voice."""
    book = _book()
    recent = [r['pillar'] for r in db.q('SELECT pillar FROM posts ORDER BY id DESC LIMIT 6')][::-1]
    pillar = pillar or playbook.pick_pillar(book, recent)
    fmt = fmt or random.choice(env.setting('posts.formats') or ['short'])
    material = _fresh_material(pillar)
    shape = {
        'short': '一条单帖,不超过 280 个权重字符(中文一个字算 2)。开头一句就要抓人。',
        'thread': '一个 3-6 条的 thread,每条之间用单独一行 --- 隔开,每条不超过 280 个权重字符;第一条要让人想点开。',
        'long': '一篇 X 长帖(Premium 长文),600-1500 字,有小标题感但不用 markdown 符号。',
    }.get(fmt, '一条单帖。')
    prompt = '\n'.join([
        playbook.voice_block(book), '',
        '这次写的内容支柱:%s —— %s' % (pillar['name'], pillar.get('what', '')),
        '可以参考的选题:' + ';'.join(pillar.get('examples') or []) if pillar.get('examples') else '',
        '这个领域最近 36 小时大家在讨论的(只作素材和时效参考,不要提这些作者、不要转述成新闻):' if material else '',
        *['  · @%s:%s' % (m['handle'], re.sub(r'\s+', ' ', m['text'])[:240]) for m in material],
        '', '写:' + shape, _lang_hint(book),
        '读者:%s。目标:%s。' % ((book.get('about') or {}).get('audience', ''), (book.get('about') or {}).get('goal', '')),
        extra,
    ])
    text = writer.write(prompt, env.setting('redlines'))
    parts = writer.split_thread(text) if fmt != 'long' else [text]
    if fmt == 'short' and len(parts) > 1:
        parts = parts[:1]
    link = (env.setting('posts.link') or '').strip()
    every = env.setting('posts.link_every') or 0
    if link and every and (db.one("SELECT COUNT(*) n FROM posts")['n'] % every == every - 1):
        parts[-1] = parts[-1].rstrip() + '\n' + link
    hit = _redline_hit(' '.join(parts))
    if hit:
        raise RuntimeError(msg('写出来的内容碰到红线({topic}),已丢弃', topic=hit))
    return {'pillar': pillar['name'], 'format': fmt, 'parts': parts, 'source': json.dumps([m['handle'] for m in material])}


def add_post(draft, due_at=None):
    mode = env.automation('posts')
    status = 'scheduled' if mode == 'auto' and due_at else 'draft'
    return db.run('INSERT INTO posts(kind, pillar, format, parts, source, status, due_at, created_at) VALUES(?,?,?,?,?,?,?,?)',
                  ('post', draft['pillar'], draft['format'], json.dumps(draft['parts'], ensure_ascii=False),
                   draft.get('source', ''), status, due_at, time.time()))


def plan_day():
    """Today's posts and sessions, spread over the hours the audience is awake."""
    if env.automation('posts') == 'off':
        return
    start = db.today_start()
    end = start + 86400
    now = time.time()
    planned = db.one("SELECT COUNT(*) n FROM posts WHERE due_at>=? AND due_at<? AND status IN ('scheduled','draft','published')",
                     (start, end))['n']
    want = max(0, min(env.setting('posts.per_day') or 0, _warm_cap('post', 99)) - planned)
    times = clock.spread_over_awake(want + 2, max(start, now + 600), end, also=human.owner_awake)[:want]
    for t in times:
        try:
            pid = add_post(write_post(), due_at=t)
            db.log(msg('写好今天的原创 #{id},{at} 发', id=pid, at=clock.fmt(t)))
        except Exception as e:
            db.log(msg('写原创失败:{error}', error=of(e)), 'warn')
            break


# ---- watching the niche --------------------------------------------------------

def _remember(posts, source):
    n = 0
    for p in posts:
        if not p.get('text'):
            continue
        if db.one('SELECT 1 FROM seen WHERE url=?', (p['url'],)):
            db.run('UPDATE seen SET views=?, likes=?, replies=?, reposts=? WHERE url=?',
                   (p['views'], p['likes'], p['replies'], p['reposts'], p['url']))
            continue
        db.run('INSERT INTO seen(url, handle, text, at, source, views, likes, replies, reposts, captured_at) '
               'VALUES(?,?,?,?,?,?,?,?,?,?)',
               (p['url'], p['handle'], p['text'], p['at'], source, p['views'], p['likes'], p['replies'],
                p['reposts'], time.time()))
        n += 1
    return n


def radar():
    """Look around the field now: the timeline, one watched account, one search -- a short visit."""
    return visit({'kind': 'session', 'minutes': random.uniform(4, 8)}, plan=['home', 'account', 'search'])


def _queue(kind, target, text='', reason='', soon=True):
    mode = env.automation({'reply': 'replies', 'quote': 'quotes', 'like': 'likes', 'follow': 'follows'}[kind])
    if mode == 'off':
        return None
    status = 'queued' if mode == 'auto' else 'pending'
    return db.run('INSERT INTO actions(kind, target_url, target_handle, target_text, text, reason, status, due_at, created_at) '
                  'VALUES(?,?,?,?,?,?,?,?,?)',
                  (kind, target.get('url'), target.get('handle'), (target.get('text') or '')[:1000], text, reason, status,
                   time.time() + (random.uniform(60, 900) if soon else 0), time.time()))


def _already(url, kind):
    return db.one('SELECT 1 FROM actions WHERE target_url=? AND kind=?', (url, kind)) is not None


REPLY = """{voice}

要回复的帖(@{handle}):
{text}

写一条回复:像同行在评论区说话,补一个对方没说到的具体东西(做法、数据、反例、亲身经验、一个好问题)。
不夸对方、不复述原帖、不推销、不带链接。一到两句,不超过 {limit} 个权重字符(中文一个字算 2)。{lang}
如果这条帖不适合回复(和账号领域无关、争议、碰红线、对方在诉苦),只输出 SKIP。"""


def write_reply(target, book):
    text = writer.write(REPLY.format(voice=playbook.voice_block(book), handle=target['handle'], text=target['text'][:1200],
                                     limit=240, lang=_lang_of(target['text'])), env.setting('redlines'))
    if text.strip().upper().startswith('SKIP') or _redline_hit(text):
        return None
    return writer.split_thread(text, 280)[0]


def _lang_of(text):
    cjk = len(re.findall(r'[㐀-鿿]', text or ''))
    return '用中文写。' if cjk > len(text or '') * 0.15 else 'Reply in the language of the post.'


def frontrow(max_drafts=4):
    """Fresh posts from watched accounts, still early (few replies): be one of the first good replies."""
    if stage() == 1:
        return 0                     # warm-up: not talking to strangers yet
    book = _book()
    age = (env.setting('frontrow.max_age_hours') or 3) * 3600
    crowd = env.setting('frontrow.max_replies_on_post') or 150
    watched = {w['handle'].lower() for w in book.get('watch') or []}
    rows = db.q('SELECT * FROM seen WHERE at>? AND replies<=? AND used IS NULL ORDER BY views DESC LIMIT 30',
                (time.time() - age, crowd))
    made = 0
    for r in rows:
        if made >= max_drafts:
            break
        if r['handle'].lower() not in watched and not r['source'].startswith('kw:'):
            continue
        if _already(r['url'], 'reply') or _redline_hit(r['text']):
            db.run("UPDATE seen SET used='skip' WHERE url=?", (r['url'],))
            continue
        try:
            text = write_reply(r, book)
        except Exception as e:
            db.log(msg('起草前排回复失败:{error}', error=of(e)), 'warn')
            break
        db.run("UPDATE seen SET used=? WHERE url=?", ('reply' if text else 'skip', r['url']))
        if text:
            _queue('reply', r, text, '前排回复')
            _queue('like', r, reason='回复前先点赞')
            made += 1
    if made:
        db.log(msg('起草前排回复 {n} 条', n=made))
    return made


QUOTE = """{voice}

这条帖正在被很多人看(@{handle},{views} 次浏览):
{text}

写一段引用转发的评论:给出你自己的判断或一个具体补充,让没看过原帖的人也能看懂你在说什么。
不复述原帖、不夸、不带链接、不超过 220 个权重字符。{lang}
如果不适合引用,只输出 SKIP。"""


def quotes(n=1):
    if cap_left('quote') <= 0:
        return 0
    book = _book()
    rows = db.q("SELECT * FROM seen WHERE at>? AND used IS NULL ORDER BY views DESC LIMIT 10", (time.time() - 12 * 3600,))
    made = 0
    for r in rows:
        if made >= n:
            break
        if _already(r['url'], 'quote') or _redline_hit(r['text']):
            continue
        if relevance(r, {'terms': _terms(book), 'watched': {w['handle'].lower() for w in book.get('watch') or [] if w.get('handle')},
                         'talked': set()}) < 0.34:
            continue                 # popular, but not the account's subject
        text = writer.write(QUOTE.format(voice=playbook.voice_block(book), handle=r['handle'], views=r['views'],
                                         text=r['text'][:1200], lang=_lang_of(r['text'])), env.setting('redlines'))
        db.run("UPDATE seen SET used='quote' WHERE url=?", (r['url'],))
        if text.strip().upper().startswith('SKIP') or _redline_hit(text):
            continue
        _queue('quote', r, writer.split_thread(text)[0], '引用高流量帖')
        made += 1
    return made


MENTION = """{voice}

有人在 X 上提到或回复了这个账号:
@{handle}:{text}
{context}

决定怎么回应,输出 JSON:{{"action": "reply" 或 "like" 或 "skip", "text": "回复内容(action 是 reply 时)"}}
- 真问题、真讨论:reply,认真回答,具体,一到三句,不超过 260 个权重字符。{lang}
- 只是附和、感谢、表情:like。
- 广告、骂人、碰红线、看不懂:skip。"""


def mentions(glance=False):
    """Readers first: answer questions, like thanks, skip noise. With answering readers off,
    or on a quick look, the notifications are only read."""
    book = _book()
    me = (book.get('learned') or {}).get('handle', '').lower()
    want = random.randint(4, 8) if glance else (env.setting('mentions.max_per_run') or 5) * 3
    items = [p for p in x.mentions(want=want) if p['handle'].lower() != me]
    if glance or env.automation('mentions') == 'off':
        for p in items:
            if not db.one('SELECT 1 FROM seen WHERE url=?', (p['url'],)):
                _remember([p], 'mention')
        return 0
    made = 0
    for p in items:
        if made >= (env.setting('mentions.max_per_run') or 5):
            break
        if db.one('SELECT 1 FROM seen WHERE url=?', (p['url'],)):
            continue
        _remember([p], 'mention')
        recent_same = db.one("SELECT 1 FROM actions WHERE kind='reply' AND target_handle=? AND created_at>?",
                             (p['handle'], time.time() - 86400))
        try:
            ans = writer.write_json(MENTION.format(voice=playbook.voice_block(book), handle=p['handle'], text=p['text'][:800],
                                                   context='', lang=_lang_of(p['text'])), env.setting('redlines'))
        except Exception as e:
            db.log(msg('处理通知失败:{error}', error=of(e)), 'warn')
            break
        act = ans.get('action') if isinstance(ans, dict) else 'skip'
        db.run("UPDATE seen SET used=? WHERE url=?", (act, p['url']))
        if act == 'reply' and ans.get('text') and not recent_same and not _redline_hit(ans['text']):
            mode = env.automation('mentions')
            if mode != 'off':
                db.run('INSERT INTO actions(kind, target_url, target_handle, target_text, text, reason, status, due_at, created_at) '
                       'VALUES(?,?,?,?,?,?,?,?,?)',
                       ('reply', p['url'], p['handle'], p['text'][:1000], writer.split_thread(ans['text'])[0], '回读者',
                        'queued' if mode == 'auto' else 'pending', time.time() + random.uniform(120, 1200), time.time()))
                made += 1
        elif act == 'like':
            _queue('like', p, reason='读者的附和')
    if made:
        db.log(msg('读者通知:起草回复 {n} 条', n=made))
    return made


def discover_follows(n=3):
    """People worth following are people the account already has something to do with: the
    accounts the plan watches, people who talked to it, authors it liked more than once.
    Never strangers just because their post was popular. They are followed during a visit,
    after a look at their page."""
    if cap_left('follow') <= 0:
        return 0                     # warm-up stage 1, or today's follows used up
    book = _book()
    done = {r['target_handle'].lower() for r in db.q("SELECT target_handle FROM actions WHERE kind='follow'") if r['target_handle']}
    me = (book.get('learned') or {}).get('handle', '').lower()
    cands = [w['handle'] for w in book.get('watch') or []]
    cands += [r['handle'] for r in db.q("SELECT handle FROM seen WHERE source='mention' GROUP BY handle")]
    cands += [r['target_handle'] for r in db.q("SELECT target_handle, COUNT(*) n FROM actions WHERE kind='like' AND status='done' "
                                               "GROUP BY target_handle HAVING n >= 2 ORDER BY n DESC")]
    random.shuffle(cands)
    made = 0
    for h in cands:
        if made >= random.randint(1, n):
            break
        if not h or h.lower() in done or h.lower() == me:
            continue
        _queue('follow', {'url': 'https://x.com/' + h, 'handle': h}, reason='同领域账号', soon=False)
        done.add(h.lower())
        made += 1
    return made


# ---- doing -------------------------------------------------------------------

def publish_due(post_id=None):
    """The next scheduled post that is due, within today's cap and the warm-up. With
    post_id, that post now: the person pressed "post now", so caps and warm-up yield."""
    if halted():
        return 0
    if post_id:
        rows = db.q("SELECT * FROM posts WHERE id=? AND status!='published'", (post_id,))
    else:
        rows = db.q("SELECT * FROM posts WHERE status='scheduled' AND due_at<=? ORDER BY due_at LIMIT 1", (time.time(),))
    for r in rows:
        if not post_id and cap_left('post') <= 0:
            return 0
        try:
            if not same_account():
                return 0
        except x.Unhealthy as e:
            on_unhealthy(e.state)
            return 0
        handle = (db.playbook().get('learned') or {}).get('handle')
        try:
            res = x.post(json.loads(r['parts']), handle=handle)
        except x.Unhealthy as e:
            on_unhealthy(e.state)
            return 0
        if res.get('ok'):
            db.run("UPDATE posts SET status='published', published_at=?, url=? WHERE id=?", (time.time(), res.get('url'), r['id']))
            db.log(msg('发出原创 #{id} {url}', id=r['id'], url=res.get('url') or ''))
        else:
            db.run("UPDATE posts SET status='failed', error=? WHERE id=?", (res.get('error'), r['id']))
            db.log(msg('原创 #{id} 没发出去:{error}', id=r['id'], error=res.get('error')), 'warn')
            after_failure(msg('发原创'), res.get('error'))
        return 1
    return 0


def same_account():
    """Is the X account signed in to the bound browser identity still the one the playbook was
    made for? Checked before anything is sent, so a changed binding or another X account signed
    in to that identity never posts, replies, likes or follows as someone else."""
    want = ((db.playbook().get('learned') or {}).get('handle') or '').lower()
    profile = env.browser_profile()
    got = (x.me() or '').lower()
    if not got:
        on_unhealthy('signed_out')
        return False
    if want and got != want:
        halt(msg('浏览器身份「{profile}」里登录的是 @{got},不是打法对应的 @{want};什么都没做。'
                 '请到 设置 › X 账号 选对身份,或在这个身份里换回 @{want}', profile=profile, got=got, want=want), 60)
        return False
    return True


def do_action(a):
    handle = (db.playbook().get('learned') or {}).get('handle')
    if a['kind'] == 'reply':
        return x.reply(a['target_url'], a['text'], handle=handle)
    if a['kind'] == 'quote':
        return x.quote(a['target_url'], a['text'], handle=handle)
    if a['kind'] == 'like':
        return x.like(a['target_url'])
    if a['kind'] == 'follow':
        return x.follow(a['target_handle'])
    return {'ok': False, 'error': 'unknown kind'}


def run_actions(limits, most=None, done=None, check=True):
    """Carry out queued actions, up to `limits` per kind and `most` in all, a person's pace apart.
    Inside a visit the account was checked when X was opened (`check=False`)."""
    done = done if done is not None else {k: 0 for k in KINDS}
    first_stage = stage() == 1
    rows = db.q("SELECT * FROM actions WHERE status='queued' AND due_at<=? ORDER BY "
                "CASE reason WHEN '回读者' THEN 0 ELSE 1 END, due_at LIMIT 40", (time.time(),))
    readers = [r for r in rows if r['reason'] == '回读者']
    rest = [r for r in rows if r['reason'] != '回读者']
    random.shuffle(rest)                         # not in the order they were queued
    rows = readers + rest
    if rows and check:
        try:
            if not same_account():
                return done
        except x.Unhealthy as e:
            on_unhealthy(e.state)
            return done
    n = 0
    for a in rows:
        k = a['kind']
        if most is not None and n >= most:
            break
        if halted() or done[k] >= limits.get(k, 0) or cap_left(k) <= 0:
            continue
        if first_stage and k == 'reply' and a['reason'] != '回读者':
            continue                 # warm-up stage 1: only answering people who talked to us
        try:
            res = do_action(a)
        except x.Stopped:
            break
        except x.Unhealthy as e:
            db.run("UPDATE actions SET status='queued' WHERE id=?", (a['id'],))
            on_unhealthy(e.state)
            break
        except browser.BrowserError as e:
            obstacle(msg('浏览器出错:{error}', error=of(e)))
            break
        if res.get('ok'):
            db.run("UPDATE actions SET status='done', done_at=?, result_url=? WHERE id=?", (time.time(), res.get('url'), a['id']))
            done[k] += 1
        else:
            db.run("UPDATE actions SET status='failed', error=?, done_at=? WHERE id=?", (res.get('error'), time.time(), a['id']))
            after_failure(KIND_NAMES[k], res.get('error'))
            break
        n += 1
        gap()
    return done


def session():
    """A visit now, as if the person opened X for a while."""
    return visit({'kind': 'session', 'minutes': random.uniform(6, 15)})


# ---- visits ----------------------------------------------------------------------
# A visit is one stretch of someone using X: it opens X, reads, likes what it reads and
# cares about, looks at an account or a search, does a few of the queued things, leaves.
# What it does and in what order is drawn afresh each time (see human.moves).

_STOP = {'with', 'your', 'that', 'this', 'from', 'what', 'have', 'about', 'into', 'more', 'like', 'just',
         'they', 'them', 'than', 'when', 'will', 'here', 'there', 'their', 'make', 'does', 'over'}


def _terms(book):
    """Words that make a post the account's kind of post: its keywords and pillar topics."""
    words = set()
    for k in book.get('keywords') or []:
        k = k.lower().strip()
        if k:
            words.add(k)
            words |= {w for w in re.split(r'[\s,，、/]+', k) if len(w) >= 3}
    for p in book.get('pillars') or []:
        for t in [p.get('name', '')] + list(p.get('examples') or []):
            words |= {w for w in re.split(r'[\s,，、/:：;；()（）.!?]+', (t or '').lower()) if len(w) >= 4}
    return words - _STOP


def relevance(post, state):
    """0 when the post has nothing to do with the account; up to 1.5 for a post on its
    topics from someone it watches or who talked to it."""
    text = (post.get('text') or '').lower()
    r = min(1.0, sum(1 for w in state['terms'] if w in text) / 3.0)
    h = (post.get('handle') or '').lower()
    if h in state['watched']:
        r += 0.5
    if h in state['talked']:
        r += 0.6
    return min(r, 1.5)


def _record(kind, post, reason, res):
    db.run('INSERT INTO actions(kind, target_url, target_handle, target_text, text, reason, status, due_at, done_at, '
           'result_url, error, created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)',
           (kind, post.get('url'), post.get('handle'), (post.get('text') or '')[:1000], '', reason,
            'done' if res.get('ok') else 'failed', time.time(), time.time(), res.get('url'), res.get('error'), time.time()))


def _like_while_reading(state):
    """Called for each post as it is read: like it there and then, now and then, if it is
    the account's kind of post. Nothing off-topic, nothing old, fewer of the huge ones."""
    def on_post(p):
        if state['likes'] <= 0 or cap_left('like') <= 0:
            return
        h = (p.get('handle') or '').lower()
        if not p.get('text') or h == state['me'] or p.get('repost_by') or p.get('pinned'):
            return
        if time.time() - (p.get('at') or 0) > 3 * 86400 or _redline_hit(p['text']) or _already(p['url'], 'like'):
            return
        r = relevance(p, state)
        if r <= 0:
            return                   # scrolled past, as a person does with what is not theirs
        chance = min(0.6, 0.12 + 0.35 * r)
        if (p.get('likes') or 0) > 5000:
            chance *= 0.4            # one more like on a huge post says little
        if state['stage'] == 1:
            chance *= 0.7
        if not human.chance(chance):
            return
        mode = env.automation('likes')
        if mode == 'off':
            return
        if mode == 'approve':
            _queue('like', p, reason='读到的相关帖')
            state['likes'] -= 1
            return
        res = x.like_here(p['url'])
        _record('like', p, '读到的相关帖', res)
        if not res.get('ok'):
            after_failure(KIND_NAMES['like'], res.get('error'))
            raise x.Stopped(halted())
        state['likes'] -= 1
        state['done']['like'] += 1
        human.sleep(random.uniform(1, 4))
    return on_post


def _pick_watched(book, state):
    """One watched account, those not looked at for a while more likely."""
    watch = [w['handle'] for w in book.get('watch') or [] if w.get('handle') and w['handle'].lower() != state['me']]
    if not watch:
        return None
    last = {r['source'][6:].lower(): r['t'] for r in db.q("SELECT source, MAX(captured_at) t FROM seen WHERE source LIKE 'watch:%' GROUP BY source")}
    weights = [1 + min(48, (time.time() - last.get(h.lower(), 0)) / 3600) for h in watch]
    return random.choices(watch, weights)[0]


# How much one visit and one day may read and load. A new account reads less: a person new
# to X does not go through hundreds of posts a day, and X watches new accounts closest.
READ = {'session': 40, 'glance': 12, 'day': 300, 'day_new': 150}
PAGES = {'session': 2, 'glance': 1, 'day': 8}          # whole-page loads (see x.BUDGET)
SEARCHES = {'day': 3, 'day_new': 1}


def today_use():
    """What has been read, loaded and searched today (the owner's day)."""
    u = db.kv_get('use') or {}
    if u.get('day') != human.day_key():
        u = {'day': human.day_key(), 'posts': 0, 'pages': 0, 'searches': 0}
    return u


def _use(**n):
    u = today_use()
    for k, v in n.items():
        u[k] = u.get(k, 0) + v
    db.kv_set('use', u)


def read_left(kind, book=None):
    """How many posts this visit may still read today."""
    new = is_new_account(book) or warmup() is not None
    f = human.slow_factor()
    day = int(READ['day_new' if new else 'day'] * f)
    return max(0, min(int(READ.get(kind, READ['session']) * f), day - today_use()['posts']))


def searches_left(book=None):
    new = is_new_account(book) or warmup() is not None
    return max(0, SEARCHES['day_new' if new else 'day'] - today_use()['searches'])


def _pick_keyword(book):
    kws = book.get('keywords') or []
    if not kws:
        return None
    recent = db.kv_get('kw_recent') or []
    fresh = [k for k in kws if k not in recent] or kws
    k = random.choice(fresh)
    db.kv_set('kw_recent', (recent + [k])[-max(1, min(3, len(kws) - 1)):])
    return k


def _maybe_follow_here(handle, state):
    """On a watched account's page: follow it, sometimes, if not yet."""
    if state['follows'] <= 0 or cap_left('follow') <= 0 or _already('https://x.com/' + handle, 'follow'):
        return
    if not human.chance(0.35):
        return
    mode = env.automation('follows')
    target = {'url': 'https://x.com/' + handle, 'handle': handle}
    if mode == 'approve':
        _queue('follow', target, reason='同领域账号')
    elif mode == 'auto':
        res = x.follow(handle, here=True)
        _record('follow', target, '同领域账号', res)
        if not res.get('ok'):
            after_failure(KIND_NAMES['follow'], res.get('error'))
            raise x.Stopped(halted())
        state['follows'] -= 1
        state['done']['follow'] += 1


def visit(v, plan=None):
    """One visit to X (see the note above). `v` is {'kind': 'session'|'glance', 'minutes'}."""
    if halted():
        return None
    book = _book()
    db.kv_set('last_x_visit', time.time())
    kind = v.get('kind', 'session')
    deadline = time.time() + float(v.get('minutes') or 10) * 60
    r = lambda key: random.randint(*(env.setting(key) or [0, 0]))
    state = {
        'me': ((book.get('learned') or {}).get('handle') or '').lower(),
        'terms': _terms(book),
        'watched': {w['handle'].lower() for w in book.get('watch') or [] if w.get('handle')},
        'talked': {r_['handle'].lower() for r_ in db.q("SELECT DISTINCT handle FROM seen WHERE source='mention'") if r_['handle']},
        'stage': stage(),
        'likes': r('sessions.likes') if kind == 'session' else random.randint(0, 2),
        'follows': r('sessions.follows') if kind == 'session' else 0,
        'done': {k: 0 for k in KINDS},
    }
    limits = ({'reply': r('sessions.replies'), 'quote': 1, 'like': 3, 'follow': max(1, state['follows'])}
              if kind == 'session' else {'reply': 1, 'quote': 0, 'like': 1, 'follow': 0})
    plan = plan or human.moves(kind, bool(book.get('watch')), bool(book.get('keywords')), first_today=not measured_today())
    on_post = _like_while_reading(state)
    # The visit's page loads: X is loaded once (if it is not open already) and then moved in.
    pages = min(PAGES.get(kind, 1), max(0, PAGES['day'] - today_use()['pages']))
    browser.LOADS['pages'] = 0
    x.BUDGET['pages'] = pages

    def want(lo, hi):
        return min(random.randint(lo, hi), read_left(kind, book))

    def took(posts):
        _use(posts=len(posts))
        return posts
    try:
        if not same_account():            # this opens X when it is not open, as a person does
            return None
        for i, move in enumerate(plan):
            if i and time.time() > deadline:
                break
            if move in ('home', 'account', 'search') and read_left(kind, book) <= 0:
                continue                  # read enough for now
            if move == 'home':
                n = want(6, 18) if kind == 'session' else want(3, 8)
                _remember(took(x.read(x.X + '/home', n, max_scrolls=random.randint(3, 6), on_post=on_post, fresh=True)), 'home')
            elif move == 'notifications':
                mentions(glance=kind == 'glance')
            elif move == 'account':
                h = _pick_watched(book, state)
                if h:
                    _remember(took(x.posts_of(h, want=want(3, 7), on_post=on_post)), 'watch:' + h)
                    _maybe_follow_here(h, state)
            elif move == 'search':
                k = _pick_keyword(book) if searches_left(book) > 0 else None
                if k:
                    _use(searches=1)
                    posts = [p for p in took(x.search(k, want=want(6, 12), latest=human.chance(0.6), on_post=on_post))
                             if not _redline_hit(p['text'])]
                    _remember(posts, 'kw:' + k)
            elif move == 'me':
                measure()
            # Between moves, a few of the queued things, not all at once.
            if human.chance(0.55):
                run_actions(limits, most=random.randint(1, 2), done=state['done'], check=False)
            human.sleep(random.uniform(4, 15))
        if time.time() < deadline + 120:
            run_actions(limits, done=state['done'], check=False)
    except x.OutOfPages:
        pass                              # would have had to reload X again: the visit ends here
    except x.Stopped:
        pass                              # stopped on the way (see obstacle): nothing more this visit
    except x.Unhealthy as e:
        on_unhealthy(e.state)
    except browser.BrowserError as e:
        obstacle(msg('浏览器出错:{error}', error=of(e)))
    finally:
        _use(pages=browser.LOADS['pages'])
        x.BUDGET['pages'] = None
    done = state['done']
    if any(done.values()):
        db.log(msg('会话:回复 {reply}、引用 {quote}、点赞 {like}、关注 {follow}', **done))
    return done


# ---- measuring and learning ---------------------------------------------------------

def measured_today():
    return db.one('SELECT 1 FROM snapshots WHERE at>?', (human._local_midnight(time.time()),)) is not None


def measure():
    """A look at the account's own page, once a day: the counts at the top and its latest
    posts, on that one page. The replies tab only when it has replied lately."""
    book = db.playbook()
    handle = (book.get('learned') or {}).get('handle')
    if not handle:
        return
    prof = x.profile(handle)
    if prof.get('followers') is not None:
        db.run('INSERT INTO snapshots(at, followers, following) VALUES(?,?,?)', (time.time(), prof['followers'], prof.get('following')))
        book['learned']['profile'] = {**(book['learned'].get('profile') or {}), **prof}
        db.save_playbook(book)
    for p in x.posts_of(handle, want=random.randint(8, 15)):
        db.run('UPDATE posts SET views=?, likes=?, replies=?, reposts=?, bookmarks=?, measured_at=? WHERE url=?',
               (p['views'], p['likes'], p['replies'], p['reposts'], p['bookmarks'], time.time(), p['url']))
    replied = db.one("SELECT 1 FROM actions WHERE kind IN ('reply','quote') AND status='done' AND result_url IS NOT NULL "
                     "AND done_at>?", (time.time() - 3 * 86400,))
    if replied:
        for p in x.posts_of(handle, want=random.randint(5, 8), include_replies=True):
            # our replies and quotes: how they did, for the numbers page
            db.run("UPDATE actions SET views=?, likes=?, replies=?, measured_at=? WHERE result_url=? AND kind IN ('reply','quote')",
                   (p['views'], p['likes'], p['replies'], time.time(), p['url']))
    db.log(msg('记录数据:粉丝 {n}', n=prof.get('followers')))


def weekly_learn():
    """What worked this week -> next week's pillar weights and posting hours."""
    book = _book()
    since = time.time() - 7 * 86400
    rows = db.q("SELECT pillar, format, published_at, views, likes, replies, reposts, bookmarks FROM posts "
                "WHERE status='published' AND published_at>? AND measured_at IS NOT NULL", (since,))
    snaps = db.q('SELECT at, followers FROM snapshots WHERE at>? ORDER BY at', (since,))
    by_pillar = {}
    for r in rows:
        by_pillar.setdefault(r['pillar'], []).append(playbook.score(r))
    avg = {k: sum(v) / len(v) for k, v in by_pillar.items()}
    overall = (sum(avg.values()) / len(avg)) if avg else 0
    changes = []
    for p in book.get('pillars') or []:
        if p['name'] in avg and overall:
            ratio = avg[p['name']] / overall
            new = round(min(3.0, max(0.3, p.get('weight', 1.0) * (0.7 + 0.3 * ratio))), 2)
            if abs(new - p.get('weight', 1.0)) >= 0.05:
                changes.append(dump(msg('「{pillar}」权重 {old} → {new}(平均互动 {avg},整体 {overall})', pillar=p['name'],
                                        old='%.2f' % p.get('weight', 1.0), new='%.2f' % new,
                                        avg='%.0f' % avg[p['name']], overall='%.0f' % overall)))
                p['weight'] = new
    # Accounts whose posts we replied to and that then engaged with us stay; others drop down the list.
    report = {
        'at': time.time(),
        'followers': [snaps[0]['followers'], snaps[-1]['followers']] if snaps else None,
        'posts': len(rows),
        'actions': {k: db.one("SELECT COUNT(*) n FROM actions WHERE kind=? AND status='done' AND done_at>?", (k, since))['n'] for k in KINDS},
        'pillars': avg,
        'changes': changes,
    }
    book.setdefault('history', []).append(report)
    book['history'] = book['history'][-12:]
    db.save_playbook(book)
    db.log(msg('周报:{posts} 条原创,调整 {changes} 处', posts=len(rows), changes=len(changes)))
    return report
