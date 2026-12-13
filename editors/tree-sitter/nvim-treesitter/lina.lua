vim.filetype.add({ extension = { lina = "lina" } })

local group = vim.api.nvim_create_augroup("LinaTreeSitter", { clear = true })

vim.api.nvim_create_autocmd("User", {
  group = group,
  pattern = "TSUpdate",
  callback = function()
    require("nvim-treesitter.parsers").lina = {
      install_info = {
        url = "https://github.com/zenDevNomad/lina-lang",
        revision = "grammar-0.1.0",
        location = "tree-sitter-lina",
        queries = "editors/tree-sitter/nvim-treesitter/queries/lina",
      },
    }
  end,
})

vim.api.nvim_create_autocmd("FileType", {
  group = group,
  pattern = "lina",
  callback = function(event)
    if vim.treesitter.language.add("lina") then
      vim.treesitter.start(event.buf)
    end
  end,
})
