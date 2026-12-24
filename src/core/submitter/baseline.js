(function() {
    try {
        var x = new XMLHttpRequest();
        x.open('GET', '__RESULTS_PATH__', false);
        x.send(null);
        if (x.status !== 200) return '0';
        var doc = new DOMParser().parseFromString(x.responseText, 'text/html');
        var rows = doc.querySelectorAll('tr[data-submission-id]');
        var max = 0;
        for (var i = 0; i < rows.length; i++) {
            var id = parseInt(rows[i].getAttribute('data-submission-id'), 10) || 0;
            if (id > max) max = id;
        }
        return String(max);
    } catch (e) { return '0'; }
})();
