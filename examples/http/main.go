// Zero-dependency Go HTTP example for Khmer TinyASR.
// Usage: go run main.go <audio_file> [language=km] [format=verbose_json]
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"mime/multipart"
	"net/http"
	"os"
	"path/filepath"
	"strings"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "Usage: go run main.go <audio_file> [language=km] [format=verbose_json|json|text|srt|vtt]")
		os.Exit(1)
	}
	audioPath := os.Args[1]
	lang := "km"
	if len(os.Args) > 2 {
		lang = os.Args[2]
	}
	format := "verbose_json"
	if len(os.Args) > 3 {
		format = os.Args[3]
	}

	baseURL := strings.TrimRight(os.Getenv("KHMER_TINYASR_URL"), "/")
	if baseURL == "" {
		baseURL = "http://127.0.0.1:8000"
	}
	apiKey := os.Getenv("KHMER_TINYASR_API_KEY")

	f, err := os.Open(audioPath)
	if err != nil {
		fmt.Fprintln(os.Stderr, "open audio:", err)
		os.Exit(1)
	}
	defer f.Close()

	var body bytes.Buffer
	writer := multipart.NewWriter(&body)
	part, err := writer.CreateFormFile("file", filepath.Base(audioPath))
	if err != nil {
		panic(err)
	}
	if _, err = io.Copy(part, f); err != nil {
		panic(err)
	}
	_ = writer.WriteField("language", lang)
	_ = writer.WriteField("response_format", format)
	_ = writer.Close()

	req, err := http.NewRequest(http.MethodPost, baseURL+"/v1/audio/transcriptions", &body)
	if err != nil {
		panic(err)
	}
	req.Header.Set("Content-Type", writer.FormDataContentType())
	if apiKey != "" {
		req.Header.Set("Authorization", "Bearer "+apiKey)
	}

	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		fmt.Fprintln(os.Stderr, "request failed:", err)
		os.Exit(1)
	}
	defer resp.Body.Close()

	raw, _ := io.ReadAll(resp.Body)
	if resp.StatusCode >= 400 {
		fmt.Fprintf(os.Stderr, "HTTP %d: %s\n", resp.StatusCode, string(raw))
		os.Exit(1)
	}

	if format == "json" || format == "verbose_json" {
		var parsed struct {
			Text     string  `json:"text"`
			Duration float64 `json:"duration"`
			Metrics  *struct {
				SpeedXRealtime float64 `json:"speed_x_realtime"`
			} `json:"metrics"`
		}
		if err := json.Unmarshal(raw, &parsed); err == nil {
			fmt.Println("Text :", parsed.Text)
			if parsed.Metrics != nil {
				fmt.Printf("Speed: %.1fx RT (%.2fs audio)\n", parsed.Metrics.SpeedXRealtime, parsed.Duration)
			}
			return
		}
	}
	fmt.Println(string(raw))
}
