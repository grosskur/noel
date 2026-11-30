// Indented as the oracle Emacs's csharp-ts-mode leaves it
// (`indent-region`), its quirks included: see
// crates/noel-syntax/src/indent/csharp.rs.
using System;
using System.Collections.Generic;

namespace Demo
{
    /* A block comment
     * with a star on its later lines,
       and one without. */
    public class Tally : IDisposable
    {
        private readonly Dictionary<string, int> counts = new();
        private static readonly int[] Sizes =
            {
                1,
                2,
            };

        public string Name { get; set; } = "tally";

        public Tally(string name,
int limit)
        : base()
        {
            Name = name;
        }

        public int Add(string word, int n)
        {
            if (n > 0 &&
                word != null)
            {
                counts[word] = n;
            }
            else if (n < 0)
                return -1;
            else
            {
                n = 0;
            }
            for (var i = 0; i < n; i++)
            {
                Console.WriteLine(
                    "{0}: {1}",
                    word,
                    i);
            }
            foreach (var pair in counts)
{
    n += pair.Value;
}
            while (n > 10)
            {
                n /= 2;
            }
            do
            {
                n--;
            } while (n > 0);
            var total = counts.Values
                .Where(v => v > 0)
                .Sum();
            var label = n > 0
                ? "some"
                : "none";
            return total +
                   n;
        }

        public string Describe(object thing)
        {
            switch (thing)
            {
                case int i:
                    return i.ToString();
                default:
                    break;
            }
            var made = new Tally("a", 1)
            {
                Name = "b",
            };
            var pair = new
            {
                made.Name,
                Size = 2,
            };
            Action<int> show = x =>
            {
                Console.WriteLine(x);
            };
            try
            {
                show(1);
            }
            catch (Exception e) when (e.Message != null)
{
    throw;
}
            finally
{
    show(2);
}
            return thing switch
            {
                null => "nothing",
                _ => thing.ToString(),
            };
        }

        public void Dispose()
        {
            #if DEBUG
            Console.WriteLine("disposed");
            #endif
            counts.Clear();
        }
    }

    enum Color
    {
        Red,
        Green,
    }
}
