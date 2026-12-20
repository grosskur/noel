import gleam/int
import gleam/list

pub type Shape {
  Circle(radius: Int)
  Rect(width: Int, height: Int)
}

pub fn area(shape: Shape) -> Int {
  case shape {
    Circle(r) -> r * r
    Rect(w, h) -> {
      let result = w * h
      result
    }
  }
}

pub fn total(shapes: List(Shape)) -> Int {
  shapes
  |> list.map(area)
  |> list.fold(0, int.add)
}
