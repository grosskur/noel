<script lang="ts">
  let foo: number = 42
</script>
{#if foo === 42}
  <p title={foo}>{foo.name}</p>
{:else}
  <p>none</p>
{/if}
<style>p { color: red; }</style>
