<?php
require_once __DIR__ . '/lib.php';

function main($argv) {
    if (count($argv) > 1 && $argv[1] === 'x') {
        return greet($argv[1]);
    }
    return greet('world');
}
