# Two-space indentation from elixir-ts-mode.
defmodule Demo.Series do
  def total(values) when is_list(values) do
    values
    |> Enum.filter(fn x -> x > 0 end)
    |> Enum.sum()
  end

  def show(total) do
    case total do
      0 ->
        :empty
      _ ->
        {:ok, total}
    end
  end
end
