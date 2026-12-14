/**
 * Runs an async task with a guaranteed cleanup callback in a module-level
 * `try / finally` block. React Compiler (babel-plugin-react-compiler v1.0)
 * currently bails out of optimizing any component or hook that contains a
 * `try { ... } finally { ... }` statement inline, so routing busy/ref cleanup
 * through this helper keeps components compiler-eligible while preserving
 * guaranteed `finally` semantics.
 */
export async function runWithFinally<T>(
  task: () => Promise<T>,
  onFinally: () => void,
): Promise<T> {
  try {
    return await task();
  } finally {
    onFinally();
  }
}
