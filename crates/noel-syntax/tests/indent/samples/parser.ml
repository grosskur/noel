module Tree = struct
  type 'a t =
    | Leaf of 'a
    | Node of
        { left: 'a t
        ; right: 'a t
        }

  let rec size = function
    | Leaf _ ->
        1
    | Node {left; right} ->
        size left + size right

  let describe tree =
    match tree with
    | Leaf _ ->
        "leaf"
    | Node _ when size tree > 4 ->
        "large"
    | Node _ ->
        "small"

  let pipeline xs =
    xs
    |> List.map size
    |> List.fold_left ( + ) 0
end
