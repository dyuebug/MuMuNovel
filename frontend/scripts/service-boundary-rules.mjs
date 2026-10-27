function normalizeContent(content) {
  return content.replace(/\r\n/g, '\n')
}

function stripComments(content) {
  return content
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '')
}

const importSourcePrefixPattern = String.raw`(?:(?:\.\.?\/)+|@\/|src\/)`
const importClausePattern = String.raw`(?:from\s+|import\s*(?:\(\s*)?)`
const forbiddenServiceFacadeImportPattern = new RegExp(
  `${importClausePattern}['"]${importSourcePrefixPattern}services\/(?:api|modularApi)['"]`,
)
const forbiddenStoreHooksFacadeImportPattern = new RegExp(
  `${importClausePattern}['"]${importSourcePrefixPattern}store\/hooks['"]`,
)
const forbiddenStoreServiceImportPattern = new RegExp(
  `${importClausePattern}['"](?:\.\.\/)+services\/`,
)
const forbiddenServiceReverseImportPattern = new RegExp(
  `${importClausePattern}['"]${importSourcePrefixPattern}(?:store|features)(?:\/|['"])`,
)

export const PROTECTED_SERVICE_FACADE_SOURCE_ROOTS = ['src']

export function hasForbiddenServiceFacadeImport(content) {
  return forbiddenServiceFacadeImportPattern.test(stripComments(normalizeContent(content)))
}

export function hasForbiddenStoreHooksFacadeImport(content) {
  return forbiddenStoreHooksFacadeImportPattern.test(stripComments(normalizeContent(content)))
}

export function hasForbiddenStoreServiceImport(content) {
  return forbiddenStoreServiceImportPattern.test(stripComments(normalizeContent(content)))
}

export function hasForbiddenServiceReverseImport(content) {
  return forbiddenServiceReverseImportPattern.test(stripComments(normalizeContent(content)))
}
