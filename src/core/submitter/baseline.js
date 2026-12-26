(function() {
    var problemName = '';
    try {
        var target = '__PROBLEM_CODE__'.toUpperCase();
        var probSelect = document.querySelector('select[name="submittedProblemIndex"]');
        if (probSelect && probSelect.options) {
            for (var j = 0; j < probSelect.options.length; j++) {
                var opt = probSelect.options[j];
                var val = (opt.value || '').toUpperCase();
                if (val === target) {
                    var txt = (opt.text || opt.textContent || '').replace(/\s+/g, ' ').trim();
                    var esc = val.replace(/[^A-Za-z0-9]/g, '');
                    var re = new RegExp('^' + esc + '\\s*(?:[-.:]|\\u2013|\\u2014)\\s*', 'i');
                    problemName = txt.replace(re, '').toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();
                    if (problemName === val.toLowerCase()) problemName = '';
                    break;
                }
            }
        }
    } catch (e) {}
    try {
        var x = new XMLHttpRequest();
        x.open('GET', '__RESULTS_PATH__', false);
        x.send(null);
        if (x.status !== 200) return '0|' + problemName;
        var doc = new DOMParser().parseFromString(x.responseText, 'text/html');
        var t = doc.title || '';
        if (t.indexOf('Just a moment') > -1 || t.indexOf('Attention Required') > -1) return '0|' + problemName;
        if (doc.querySelector('#enterForm, input[name="handleOrEmail"]')) return '0|' + problemName;
        var rows = doc.querySelectorAll('tr[data-submission-id]');
        if (rows.length === 0) {
            if (doc.querySelector('.status-frame-datatable, table.submissions, .datatable')) {
                return 'EMPTY|' + problemName;
            }
            return '0|' + problemName;
        }
        var max = 0;
        for (var i = 0; i < rows.length; i++) {
            var id = parseInt(rows[i].getAttribute('data-submission-id'), 10) || 0;
            if (id > max) max = id;
        }
        return (max > 0 ? String(max) : '0') + '|' + problemName;
    } catch (e) { return '0|' + problemName; }
})();
