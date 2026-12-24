(function() {
    var known = (typeof ZCH_ID !== 'undefined' && ZCH_ID) ? String(ZCH_ID) : '';
    try {
        var base = (typeof ZCH_BASE !== 'undefined') ? (parseInt(ZCH_BASE, 10) || 0) : 0;
        var target = '__PROBLEM_CODE__';
        var say = function(state) { return known + '|' + state; };
        var challenged = function(d) {
            var t = d.title || '';
            return t.indexOf('Just a moment') > -1 || t.indexOf('Attention Required') > -1;
        };
        // An error page instead of Codeforces: it will not change by itself.
        var refused = function(d) {
            var t = ((d.title || '') + ' ' + (d.body ? d.body.textContent.slice(0, 200) : '')).toLowerCase();
            return t.indexOf('403') > -1 && t.indexOf('forbidden') > -1;
        };

        if (challenged(document)) return say('CAPTCHA');
        if (refused(document)) return say('BLOCKED: 403');
        var url = document.location.href;
        if (url.indexOf('/submit') > -1) {
            var eSub = document.querySelector('.error.for__submittedProblemCode, .error.for__source');
            if (eSub && eSub.textContent.trim() !== '') {
                if (eSub.textContent.toLowerCase().indexOf('captcha') > -1) return say('CAPTCHA');
                return say('REJECTED: ' + eSub.textContent.trim());
            }
            var ws = document.querySelectorAll('.cf-turnstile, #turnstile-wrapper, .g-recaptcha');
            for (var w = 0; w < ws.length; w++) { if (ws[w].innerHTML.trim() !== '') return say('CAPTCHA'); }
            if (document.querySelector('iframe[src*="captcha"], iframe[src*="challenge"], iframe[src*="turnstile"]')) return say('CAPTCHA');
            return say('WAIT');
        }

        var x = new XMLHttpRequest();
        x.open('GET', '__RESULTS_PATH__', false);
        x.send(null);
        if (x.status === 403 || x.status === 429) return say('BLOCKED: ' + x.status);
        if (x.status !== 200) return say('WAIT: results page answered ' + x.status);
        var doc = new DOMParser().parseFromString(x.responseText, 'text/html');
        if (challenged(doc)) return say('CAPTCHA_FETCH');

        var codesOf = function(row) {
            var out = [];
            var links = row.querySelectorAll('a[href*="/problem/"]');
            for (var i = 0; i < links.length; i++) {
                var h = links[i].getAttribute('href') || '';
                var m = h.match(/\/(?:contest|gym)\/(\d+)\/problem\/([A-Za-z0-9]+)/) ||
                        h.match(/\/problemset\/problem\/(\d+)\/([A-Za-z0-9]+)/);
                if (m) { out.push(m[2].toUpperCase()); out.push((m[1] + m[2]).toUpperCase()); }
            }
            return out;
        };
        var isOurs = function(row) {
            var codes = codesOf(row);
            return codes.length === 0 || codes.indexOf(target) > -1;
        };

        var rows = doc.querySelectorAll('tr[data-submission-id]');
        var row = null;
        var bestId = 0;
        for (var r = 0; r < rows.length; r++) {
            var id = parseInt(rows[r].getAttribute('data-submission-id'), 10) || 0;
            if (known) {
                if (String(id) === known) { row = rows[r]; break; }
            } else if (isOurs(rows[r])) {
                // With a baseline: the oldest new submission (ours came first).
                // Without one: the newest submission for this problem.
                if (base > 0) {
                    if (id > base && (row === null || id < bestId)) { row = rows[r]; bestId = id; }
                } else if (row === null || id > bestId) { row = rows[r]; bestId = id; }
            }
        }
        if (!row) return say('RELOAD: Waiting for submission');

        known = row.getAttribute('data-submission-id') || known;
        var cell = row.querySelector('td.status-verdict-cell') || row.querySelector('.submissionVerdictWrapper');
        var vt = cell ? cell.textContent.replace(/\s+/g, ' ').trim() : '';
        var waiting = cell && cell.getAttribute('waiting') === 'true';
        if (!vt || waiting || /running|queue|judging|testing|pending/i.test(vt)) {
            return say('RELOAD: ' + (vt || 'In queue'));
        }
        return say('RESULT: ' + vt);
    } catch (e) { return known + '|WAIT'; }
})();
