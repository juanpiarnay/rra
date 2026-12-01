<?php
// Batch-oracle driver for PHP string functions: similar_text, levenshtein, soundex, metaphone.
while (($line = fgets(STDIN)) !== false) {
    $r = json_decode($line, true);
    $a = $r['args'];
    try {
        switch ($r['fn']) {
            case 'similar_text':
                $sim = similar_text($a[0], $a[1], $pct);
                $ok = [$sim, $pct];
                break;
            case 'levenshtein':
                $ok = count($a) > 2 ? levenshtein($a[0], $a[1], $a[2], $a[3], $a[4]) : levenshtein($a[0], $a[1]);
                break;
            case 'soundex':
                $ok = soundex($a[0]);
                break;
            default:
                throw new Error('unknown fn: ' . $r['fn']);
        }
        $out = ['id' => $r['id'], 'ok' => $ok];
    } catch (Throwable $e) {
        $out = ['id' => $r['id'], 'error' => get_class($e) . ': ' . $e->getMessage()];
    }
    echo json_encode($out, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION), "\n";
}
