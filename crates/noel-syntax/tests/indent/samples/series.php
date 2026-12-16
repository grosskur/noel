<?php
// Four-space indentation with two spaces in HTML.
class Series {
    public function total(array $values): int {
        $sum = 0;
        foreach ($values as $value) {
            if ($value > 0) {
                $sum += $value;
            }
        }
        return $sum;
    }
}
?>
<div>
  <strong><?= $series->total($values) ?></strong>
</div>
