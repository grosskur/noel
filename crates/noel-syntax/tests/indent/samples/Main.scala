// Two spaces, both braced and Scala 3 indentation syntax.
package sample

case class Item(name: String, size: Int)

object Main {
  def show(item: Item): String = {
    val size = item.size
    s"${item.name}: $size"
  }
}

trait Catalog:
  def lookup(key: String): Option[Item]

  def description(key: String): String =
    lookup(key) match
      case Some(item) =>
        Main.show(item)
      case None => "missing"
