// The order, its arg, priced: {"total": ..., "tax": ...} with 20% tax, as
// actions/python/price does, built into a WebAssembly module with
// `itero ws build price-go`. An ordinary Go program: it reads the state on
// stdin and prints its output.
package main

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
)

func cents(x float64) float64 { return math.Round(x*100) / 100 }

func main() {
	var in struct {
		Args struct {
			Order struct {
				Total float64 `json:"total"`
			} `json:"order"`
		} `json:"args"`
	}
	if err := json.NewDecoder(os.Stdin).Decode(&in); err != nil {
		fmt.Fprintln(os.Stderr, "price-go: the state on stdin:", err)
		os.Exit(1)
	}
	total := in.Args.Order.Total
	tax := cents(total * 0.20)
	json.NewEncoder(os.Stdout).Encode(map[string]float64{"total": cents(total + tax), "tax": tax})
}
