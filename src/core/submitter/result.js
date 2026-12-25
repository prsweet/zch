(function() {
    var known = (typeof ZCH_ID !== 'undefined' && ZCH_ID) ? String(ZCH_ID) : '';
    try {
        var baseRaw = (typeof ZCH_BASE !== 'undefined' && ZCH_BASE !== null) ? String(ZCH_BASE).trim() : '';
        var emptyBaseline = baseRaw === 'EMPTY';
        var base = emptyBaseline ? 0 : (parseInt(baseRaw, 10) || 0);
        var hasBaseline = emptyBaseline || base > 0;
        var target = '__PROBLEM_CODE__';
        var resultsPath = '__RESULTS_PATH__';
        var targetContestMatch = resultsPath.match(/\/(?:contest|gym)\/(\d+)\//);
        var targetContestId = targetContestMatch ? targetContestMatch[1] : '';
        var targetIsProblemset = !targetContestId;
        var targetName = ((typeof ZCH_NAME !== 'undefined' && ZCH_NAME) ? String(ZCH_NAME) : '__PROBLEM_NAME__')
            .toLowerCase()
            .replace(/[^a-z0-9]+/g, ' ')
            .trim();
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
        var isVisible = function(el) {
            if (!el || el.hidden) return false;
            var st = el.style;
            if (st && (st.display === 'none' || st.visibility === 'hidden')) return false;
            if (el.getAttribute && el.getAttribute('hidden') !== null) return false;
            return true;
        };
        var hasSolvedToken = function(sel) {
            var inp = document.querySelector(sel);
            return !!(inp && String(inp.value || '').trim() !== '');
        };

        if (challenged(document)) return say('CAPTCHA');
        if (refused(document)) return say('BLOCKED: 403');
        var url = document.location.href;
        if (url.indexOf('/submit') > -1) {
            var errSel = '.error.for__submittedProblemCode, .error.for__source, .error.for__submittedProblemIndex, .error.for__programTypeId, .error.for__sourceFile, .error.for__contestId, form.submit-form .error, #submitForm .error, .alert-danger';
            var errs = document.querySelectorAll(errSel);
            for (var eIdx = 0; eIdx < errs.length; eIdx++) {
                var eEl = errs[eIdx];
                if (!isVisible(eEl)) continue;
                var eText = (eEl.textContent || '').replace(/\s+/g, ' ').trim();
                if (!eText) continue;
                if (/captcha|turnstile|verify you are human/i.test(eText)) return say('CAPTCHA');
                return say('REJECTED: ' + eText);
            }
            var turnstile = document.querySelectorAll('.cf-turnstile, #turnstile-wrapper');
            for (var tIdx = 0; tIdx < turnstile.length; tIdx++) {
                if (turnstile[tIdx].innerHTML.trim() !== '' && !hasSolvedToken('input[name="cf-turnstile-response"]')) {
                    return say('CAPTCHA');
                }
            }
            var recaptcha = document.querySelectorAll('.g-recaptcha');
            for (var gIdx = 0; gIdx < recaptcha.length; gIdx++) {
                if (recaptcha[gIdx].innerHTML.trim() !== '' && !hasSolvedToken('textarea[name="g-recaptcha-response"], input[name="g-recaptcha-response"]')) {
                    return say('CAPTCHA');
                }
            }
            var capFrame = document.querySelector('iframe[src*="captcha"], iframe[src*="challenge"], iframe[src*="turnstile"]');
            if (capFrame) {
                var capSrc = (capFrame.getAttribute('src') || '').toLowerCase();
                var solved = capSrc.indexOf('turnstile') > -1
                    ? hasSolvedToken('input[name="cf-turnstile-response"]')
                    : hasSolvedToken('textarea[name="g-recaptcha-response"], input[name="g-recaptcha-response"], input[name="cf-turnstile-response"]');
                if (!solved) return say('CAPTCHA');
            }
            return say('WAIT');
        }

        var x = new XMLHttpRequest();
        x.open('GET', resultsPath, false);
        x.send(null);
        if (x.status === 403 || x.status === 429) return say('BLOCKED: ' + x.status);
        if (x.status !== 200) return say('WAIT: results page answered ' + x.status);
        var doc = new DOMParser().parseFromString(x.responseText, 'text/html');
        if (challenged(doc)) return say('CAPTCHA_FETCH');

        var parseRowLinks = function(row) {
            var out = [];
            var links = row.querySelectorAll('a[href*="/problem/"]');
            for (var i = 0; i < links.length; i++) {
                var h = links[i].getAttribute('href') || '';
                var m = h.match(/\/(?:contest|gym)\/(\d+)\/problem\/([A-Za-z0-9]+)/) ||
                        h.match(/\/problemset\/problem\/(\d+)\/([A-Za-z0-9]+)/);
                if (m) {
                    var contestId = m[1];
                    var index = m[2].toUpperCase();
                    var fullCode = (contestId + index).toUpperCase();
                    var rawText = (links[i].textContent || '').replace(/\s+/g, ' ').trim();
                    var re = new RegExp('^(?:' + fullCode + '|' + index + ')\\s*(?:[-.:]|\\u2013|\\u2014)\\s*', 'i');
                    var name = rawText.replace(re, '').toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();
                    if (name === index.toLowerCase() || name === fullCode.toLowerCase()) name = '';
                    out.push({ contestId: contestId, index: index, fullCode: fullCode, name: name });
                }
            }
            return out;
        };
        var matchKind = function(row) {
            var refs = parseRowLinks(row);
            if (refs.length === 0) return { kind: 'none', fullCode: '' };
            for (var i = 0; i < refs.length; i++) {
                var ref = refs[i];
                if (targetIsProblemset) {
                    if (ref.fullCode === target) return { kind: 'exact', fullCode: ref.fullCode };
                } else if (ref.index === target) {
                    if (ref.contestId === targetContestId || !targetName || !ref.name || ref.name === targetName) {
                        return { kind: 'exact', fullCode: ref.fullCode };
                    }
                }
            }
            if (targetName.length >= 2) {
                for (var j = 0; j < refs.length; j++) {
                    if (refs[j].name && refs[j].name === targetName) {
                        return { kind: 'twin', fullCode: refs[j].fullCode };
                    }
                }
            }
            return { kind: 'none', fullCode: '' };
        };

        var rows = doc.querySelectorAll('tr[data-submission-id]');
        var row = null;
        var exactRow = null;
        var exactId = 0;
        var twinRow = null;
        var twinId = 0;
        var twinCodes = {};
        var twinCodeCount = 0;
        for (var r = 0; r < rows.length; r++) {
            var id = parseInt(rows[r].getAttribute('data-submission-id'), 10) || 0;
            if (known) {
                if (String(id) === known) { row = rows[r]; break; }
            } else if (hasBaseline && id > base) {
                var mk = matchKind(rows[r]);
                if (mk.kind === 'exact') {
                    // With a baseline: the oldest new submission (ours came first).
                    if (exactRow === null || id < exactId) { exactRow = rows[r]; exactId = id; }
                } else if (mk.kind === 'twin') {
                    if (!Object.prototype.hasOwnProperty.call(twinCodes, mk.fullCode)) {
                        twinCodes[mk.fullCode] = true;
                        twinCodeCount++;
                    }
                    if (twinRow === null || id < twinId) { twinRow = rows[r]; twinId = id; }
                }
            }
        }
        if (!known) {
            if (exactRow !== null) row = exactRow;
            else if (twinRow !== null && twinCodeCount === 1) row = twinRow;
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
