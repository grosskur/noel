// Tools (and tests).
using System.Collections.Generic;

namespace Demo
{
    /* A block (comment]. */
    [Serializable]
    public class Shape<T> : Base, IThing where T : class
    {
        private readonly Dictionary<string, List<T>> items = new();
        public string Name { get; set; } = "a (b";
        public char Open = '(';

        public Shape(string name, params T[] rest) : base(name)
        {
            Name = name ?? @"c:\dir";
        }

        public int Count(int[] xs, Func<int, bool> keep)
        {
            var n = 0;
            foreach (var x in xs)
            {
                if (keep(x) && (x > 0 || xs[0] == x)) { n++; }
            }
            switch (n) { case 0: return -1; default: break; }
            return $"{Name}: {n}".Length + items["k"].Count;
        }
    }

    enum Color { Red, Green = 2 }
}
