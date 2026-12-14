/**
 * Runs an async operation with a guaranteed cleanup callback outside React
 * component/hook bodies. React Compiler 1.0 bails out on `try ... finally`
 * statements inside compiled components and hooks, so delegating the finalizer
 * here preserves exact exception/cleanup semantics while keeping full compiler
 * optimization.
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

/**
 * Runs an async operation with error and optional cleanup handlers outside React
 * component/hook bodies so React Compiler 1.0 does not bail out on `try/catch`
 * blocks containing conditional/optional value blocks or `finally` clauses.
 */
export async function runWithErrorHandling<T>(
  task: () => Promise<T>,
  onError: (error: unknown) => T | Promise<T>,
  onFinally?: () => void,
): Promise<T> {
  try {
    return await task();
  } catch (error) {
    return await onError(error);
  } finally {
    onFinally?.();
  }
}

/**
 * Throws an error from a module-level helper so compiled components/hooks do
 * not contain a `throw` statement directly inside a `try/catch` block (which
 * currently bails out React Compiler 1.0).
 */
export function throwError(error: unknown): never {
  if (typeof error === "string") throw new Error(error);
  throw error;
}
