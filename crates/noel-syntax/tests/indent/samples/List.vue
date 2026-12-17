<template>
  <p v-if="foo === 42" @click.stop="toggle(item)" :title="item.name">{{ item.name }}</p>
</template>
<script lang="ts" setup>
  const foo: number = 42
</script>
<style scoped>p { color: red; }</style>
