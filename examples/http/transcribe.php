<?php
// Zero-dependency PHP cURL example for Khmer TinyASR.
// Usage: php transcribe.php <audio_file> [language=km] [format=verbose_json]

if ($argc < 2) {
    fwrite(STDERR, "Usage: php transcribe.php <audio_file> [language=km] [format=verbose_json|json|text|srt|vtt]\n");
    exit(1);
}

$audioPath = $argv[1];
$lang = $argv[2] ?? 'km';
$format = $argv[3] ?? 'verbose_json';

$baseUrl = rtrim(getenv('KHMER_TINYASR_URL') ?: 'http://127.0.0.1:8000', '/');
$apiKey = getenv('KHMER_TINYASR_API_KEY') ?: '';

$ch = curl_init($baseUrl . '/v1/audio/transcriptions');
$fields = [
    'file' => new CURLFile($audioPath, 'application/octet-stream', basename($audioPath)),
    'language' => $lang,
    'response_format' => $format,
];

$headers = [];
if ($apiKey !== '') {
    $headers[] = 'Authorization: Bearer ' . $apiKey;
}

curl_setopt_array($ch, [
    CURLOPT_POST => true,
    CURLOPT_POSTFIELDS => $fields,
    CURLOPT_HTTPHEADER => $headers,
    CURLOPT_RETURNTRANSFER => true,
    CURLOPT_TIMEOUT => 120,
]);

$response = curl_exec($ch);
$status = curl_getinfo($ch, CURLINFO_HTTP_CODE);
$err = curl_error($ch);
curl_close($ch);

if ($response === false || $status >= 400) {
    fwrite(STDERR, "HTTP {$status}: " . ($err ?: $response) . "\n");
    exit(1);
}

if ($format === 'json' || $format === 'verbose_json') {
    $data = json_decode($response, true);
    echo "Text : " . ($data['text'] ?? '') . "\n";
    if (isset($data['metrics']['speed_x_realtime'])) {
        echo "Speed: {$data['metrics']['speed_x_realtime']}x RT ({$data['duration']}s audio)\n";
    }
} else {
    echo $response . "\n";
}
