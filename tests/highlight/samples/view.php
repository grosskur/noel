<?php
namespace Demo;

use DateTime;
const LIMIT = 12;

/** Format a greeting.
 * @param string $name Display name
 * @return string
 */
function greet(string $name): string {
    return "Hi $name";
}

final class View {
    private int $count = 0;

    public function render(array $items): void {
        // Show active entries.
        foreach ($items as $item) {
            if ($item->active) {
                echo greet($item->name);
                $this->count++;
            }
        }
    }
}
?>
<section id="card">
  <h1><?= greet('Sam') ?></h1>
  <script>const ready = true;</script>
  <style>h1 { color: red; }</style>
</section>
