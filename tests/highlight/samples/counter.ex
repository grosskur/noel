defmodule Demo.Counter do
  @moduledoc "Track the number of events."
  alias Demo.User
  @limit 10

  # Count only active users.
  def count(users) when is_list(users) do
    users
    |> Enum.filter(& &1.active)
    |> length()
  end

  defp label(n) do
    case n do
      0 -> :empty
      x when x > @limit -> {:many, x}
      _ -> "count: #{n}"
    end
  end

  def render(assigns) do
    ~H"""
    <p class="total">{@count}</p>
    """
  end
end
