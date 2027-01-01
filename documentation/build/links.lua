function Link(link)
  local path, fragment = link.target:match("^([^#]*)(.*)$")
  if not path:match("^[%a][%w+.-]*:") and not path:match("^/") then
    path = path:gsub("README%.md$", "index.html"):gsub("%.md$", ".html")
    link.target = path .. fragment
  end
  return link
end
