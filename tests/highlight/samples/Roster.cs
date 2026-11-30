#define TRACE_ROSTER
#nullable enable
// Keeps a roster of members, to show C#'s syntax.
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;

namespace Demo.Rosters
{
    /// <summary>What a member does.</summary>
    public enum Role { Guest, Member = 2, Admin }

    public interface IRoster<T> where T : class
    {
        int Count { get; }
        bool TryFind(string name, out T? found);
    }

    public record Member(string Name, Role Role, int? Age = null);

    public readonly struct Span2
    {
        public readonly int Start, Length;
        public Span2(int start, int length) { Start = start; Length = length; }
        public static Span2 operator +(Span2 a, int n) => new Span2(a.Start, a.Length + n);
    }

    /* A block comment
     * over two lines. */
    [Serializable]
    [Obsolete("use " + nameof(Roster2), error: false)]
    public sealed class Roster : IRoster<Member>, IDisposable
    {
        private const int Limit = 0x7f;
        private static readonly char[] Separators = { ',', ';', '\t' };
        private readonly Dictionary<string, Member> members = new();
        private double ratio = 1.5e3, share = .25;

        public event EventHandler<Member>? Added;
        public int Count => members.Count;
        public string Title { get; set; } = "Roster \"one\"\n";
        public Member? Newest { get; private set; }

        public Roster(IEnumerable<Member> initial, params string[] tags)
        {
            foreach (var member in initial)
            {
                Add(member);
            }
            Title = tags.Length > 0 ? tags[0] : Title;
        }

        public bool TryFind(string name, out Member? found)
        {
            if (name is null || name.Length == 0)
            {
                found = null;
                return false;
            }
            return members.TryGetValue(name.Trim(), out found);
        }

        public void Add(Member member)
        {
            if (members.Count >= Limit) throw new InvalidOperationException($"full at {Limit}");
            members[member.Name] = member;
            Newest = member;
            Added?.Invoke(this, member);
#if TRACE_ROSTER
            Console.WriteLine(@"added ""{0}"" to c:\rosters", member.Name);
#else
            Console.WriteLine("added");
#endif
        }

        public string Describe(object thing) => thing switch
        {
            Member { Role: Role.Admin } m => $"admin {m.Name,-10}",
            Member m when m.Age is > 17 and < 65 => m.Name.ToUpper(),
            int n => (n * 2).ToString(),
            null => "nothing",
            _ => thing.ToString() ?? """raw "text" here""",
        };

        public IEnumerable<string> Names(Func<Member, bool> keep)
        {
            var chosen = from m in members.Values
                         where keep(m) && m.Role != Role.Guest
                         orderby m.Name descending
                         select m.Name;
            var lengths = chosen.Select(n => n.Length).ToList();
            ratio = lengths.Count == 0 ? share : lengths.Average();
            return chosen;
        }

        public async Task<int> SaveAsync(string path)
        {
            #region writing
            try
            {
                using var writer = new System.IO.StreamWriter(path);
                foreach (var (name, member) in members)
                {
                    await writer.WriteLineAsync(name + Separators[0] + (int)member.Role);
                }
            }
            catch (System.IO.IOException e) when (e.Message != null)
            {
                return -1;
            }
            finally
            {
                Newest = default;
            }
            #endregion
            return members.Count;
        }

        public void Dispose()
        {
#pragma warning disable CS0618
            var old = new Roster2 { Name = "old", Size = 3 };
#pragma warning restore CS0618
            var pair = new { old.Name, Twice = old.Size * 2 };
            if (pair.Twice is int twice and > 0) do { twice--; } while (twice > 0);
            lock (members) { members.Clear(); }
        }
    }

    public class Roster2
    {
        public string Name = "";
        public int Size;
    }
}
