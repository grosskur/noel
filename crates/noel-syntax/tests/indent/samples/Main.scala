// Two spaces, both braced and Scala 3 indentation syntax.
package sample

case class Item(
  name: String,
  size: Int,
)

/** Formats items for display.
  * Keeps two-space ScalaDoc alignment.
  */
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
      case Some(item)
          if item.size > 0 =>
        Main.show(item)
      // Missing or empty item.
      case _ => "missing"

  def names(keys: List[String]): List[String] =
    keys
      .flatMap {
        case k if k.nonEmpty => lookup(k)
        case _ => None
      }
      .map(_.name)
end Catalog
