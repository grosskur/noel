using System;
using System.Collections.Generic;

namespace Demo;

public class Tally
{
    private readonly Dictionary<string, int> counts = new();
    public string Name { get; set; } = "a. b";
    public event EventHandler Changed;

    public int Add(string word, int n)
    {
        if (n > 0 && (word != null || n == 1))
        {
            counts[word] = n + 1;
            return n;
        }
        foreach (var w in counts.Keys) { Console.WriteLine(w, "s. t"); }
        var t = new List<int> { 1, 2 };
        do { n--; } while (n > 0);
        throw new Exception($"no {word}");
    }
}

enum Color { Red, Green }
