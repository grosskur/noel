module Tree : sig
  type 'a t =
    | Leaf of 'a
    | Node of
        { left: 'a t
        ; right: 'a t
        }

  val size :
       'a t
    -> int

  val describe : 'a t -> string
end
